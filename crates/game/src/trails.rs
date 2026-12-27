//! Huellas de las orugas en la arena.
//!
//! Detrás de la última rueda de cada lado crece una cinta apoyada en el suelo, partida en tramos. El dibujo de los eslabones y el
//! relieve los hace `trail.wesl`. Con el tiempo el viento las borra.

use bevy::{
    asset::RenderAssetUsages,
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError},
    shader::ShaderRef,
};

use crate::{
    terrain::Terrain,
    vehicle::{Tank, VehicleState, spec::TrackSpec},
};

/// Segundos hasta que el viento la borra, y desde cuándo se empieza a notar. `ESTIMADO`
const LIFETIME: f32 = 300.0;
const FADE_FROM: f32 = 180.0;
/// Metros entre cortes de la cinta.
const STEP: f32 = 0.25;
/// Cortes de cada tramo.
const CHUNK: usize = 64;
/// Lo que sobresale la cinta de la oruga, para la arena que se levanta en los bordes.
const MARGIN: f32 = 0.11;
/// Con la rueda más lejos del suelo que esto, no marca.
const CONTACT: f32 = 0.10;
/// El reloj de los shaders vuelve a cero cada tantos segundos.
const CLOCK: f32 = 3600.0;

pub struct TrailsPlugin;

impl Plugin for TrailsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<TrailMaterial>::default()).add_systems(Update, (start_trails, lay_trails, wear_off));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct TrailMaterial {
    #[uniform(0)]
    shape: TrailShape,
}

#[derive(ShaderType, Clone)]
struct TrailShape {
    half_width: f32,
    pitch: f32,
    chevron: f32,
    lifetime: f32,
    fade_from: f32,
}

impl Material for TrailMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/trail.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Multiply
    }

    /// Se dibujan antes que el humo y el polvo, que van por encima.
    fn depth_bias(&self) -> f32 {
        -1.0e5
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Al retroceder la cinta se pliega y se ve del revés.
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.bias.constant = 60;
            depth.bias.slope_scale = 1.5;
        }
        Ok(())
    }
}

/// Un tramo de huella.
#[derive(Component)]
pub struct Trail {
    expires: f32,
}

/// Corte de la cinta.
#[derive(Clone, Copy)]
struct Section {
    center: Vec3,
    right: Vec3,
    normal: Vec3,
    /// Metros desde el comienzo de la huella.
    along: f32,
    born: f32,
    strength: f32,
}

/// Tramo que todavía crece.
struct Strip {
    entity: Entity,
    mesh: Handle<Mesh>,
    sections: Vec<Section>,
}

/// Lo que van dejando las dos orugas de un tanque.
#[derive(Component)]
struct Trailing {
    material: Handle<TrailMaterial>,
    strips: [Option<Strip>; 2],
}

fn start_trails(
    mut commands: Commands,
    mut materials: ResMut<Assets<TrailMaterial>>,
    tanks: Query<(Entity, &Tank), Without<Trailing>>,
) {
    for (entity, tank) in &tanks {
        let TrackSpec { width, link_pitch, chevron, .. } = tank.0.track;
        let shape = TrailShape { half_width: width / 2.0, pitch: link_pitch, chevron, lifetime: LIFETIME, fade_from: FADE_FROM };
        commands.entity(entity).insert(Trailing { material: materials.add(TrailMaterial { shape }), strips: [None, None] });
    }
}

fn lay_trails(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut tanks: Query<(&Tank, &VehicleState, &Transform, &mut Trailing)>,
) {
    let now = time.elapsed_secs();
    for (tank, state, place, mut trailing) in &mut tanks {
        let track = &tank.0.track;
        let Some(&rear) = track.wheels_z.last() else { continue };
        let Trailing { material, strips } = &mut *trailing;
        for (strip, side) in strips.iter_mut().zip([-1.0, 1.0]) {
            let foot = place.transform_point(Vec3::new(side * track.center_x, 0.0, rear));
            let ground = terrain.surface(foot.x, foot.z);
            if state.grounded == 0 || foot.y - ground > CONTACT {
                *strip = None;
                continue;
            }
            let normal = terrain.normal(foot.x, foot.z, 0.4);
            let center = Vec3::new(foot.x, ground, foot.z);
            let last = strip.as_ref().and_then(|strip| strip.sections.last().copied());
            let gap = last.map_or(0.0, |last| last.center.distance(center));
            if last.is_some() && gap < STEP {
                continue;
            }
            // Un salto así solo pasa al enderezar el tanque o al ponerlo en otro lado.
            let last = last.filter(|_| gap < 8.0 * STEP);
            let section = Section {
                center,
                right: place.right().reject_from_normalized(normal).normalize_or(Vec3::X),
                normal,
                along: last.map_or(0.0, |last| last.along + gap),
                born: now,
                // Arranca de a poco, y en la roca casi no marca.
                strength: if last.is_some() { 1.0 - ((1.0 - normal.y - 0.05) / 0.10).clamp(0.0, 0.9) } else { 0.0 },
            };
            let full = strip.as_ref().is_some_and(|strip| strip.sections.len() >= CHUNK);
            if last.is_none() || full {
                let mesh = meshes.reserve_handle();
                let look =
                    (Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), NoAutoAabb, NotShadowCaster, NotShadowReceiver);
                let entity = commands.spawn((Name::new("Huella"), look, Visibility::Hidden)).id();
                // El tramo nuevo empieza donde terminó el anterior.
                *strip = Some(Strip { entity, mesh, sections: last.into_iter().collect() });
            }
            let Some(strip) = strip else { continue };
            strip.sections.push(section);
            if strip.sections.len() < 2 {
                commands.entity(strip.entity).insert(Trail { expires: now + LIFETIME });
                continue;
            }
            let (mesh, bounds) = ribbon(&strip.sections, track.width / 2.0 + MARGIN, &terrain);
            if meshes.insert(&strip.mesh, mesh).is_ok() {
                commands.entity(strip.entity).insert((Trail { expires: now + LIFETIME }, bounds, Visibility::Inherited));
            }
        }
    }
}

/// Saca los tramos que ya no se ven.
fn wear_off(mut commands: Commands, time: Res<Time>, trails: Query<(Entity, &Trail)>) {
    for (entity, trail) in &trails {
        if time.elapsed_secs() > trail.expires {
            commands.entity(entity).despawn();
        }
    }
}

/// Malla de una cinta apoyada en el suelo.
fn ribbon(sections: &[Section], half_width: f32, terrain: &Terrain) -> (Mesh, Aabb) {
    const ACROSS: [f32; 3] = [-1.0, 0.0, 1.0];
    let count = sections.len() * ACROSS.len();
    let (mut positions, mut normals, mut tangents) =
        (Vec::with_capacity(count), Vec::with_capacity(count), Vec::with_capacity(count));
    let (mut across, mut life) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for section in sections {
        let forward = section.normal.cross(section.right);
        for side in ACROSS {
            let x = side * half_width;
            let mut point = section.center + section.right * x;
            point.y = terrain.surface(point.x, point.z) + 0.006;
            positions.push(point);
            normals.push(section.normal);
            tangents.push(forward.extend(1.0));
            across.push(Vec2::new(x, section.along));
            life.push(Vec2::new(section.born % CLOCK, section.strength));
        }
    }
    let wide = ACROSS.len() as u32;
    let indices = (1..sections.len() as u32)
        .flat_map(|row| (1..wide).map(move |col| (row * wide + col, (row - 1) * wide + col)))
        .flat_map(|(new, old)| [old - 1, old, new - 1, new - 1, old, new])
        .collect();
    let bounds = Aabb::enclosing(&positions).unwrap_or_default();
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, across)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, life)
        .with_inserted_indices(Indices::U32(indices));
    (mesh, bounds)
}
