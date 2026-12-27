//! Rocas, piedras, arbustos y chumberas repartidos por el terreno.

use avian3d::prelude::*;
use bevy::{
    camera::visibility::VisibilityRange,
    gltf::{Gltf, GltfMesh},
    light::NotShadowCaster,
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::Face,
};

use crate::{
    noise::{fbm, hash},
    physics::ground_layers,
    terrain::{SIZE, Terrain, load_linear},
    vehicle::{Tank, VehicleState},
};

struct Kind {
    /// Prefijo de las piezas en los modelos y nombre de sus texturas.
    name: &'static str,
    variants: usize,
    /// Lado de la celda en la que puede aparecer uno, en metros.
    cell: f32,
    /// Probabilidad máxima por celda.
    density: f32,
    scale: (f32, f32),
    view_distance: f32,
    casts_shadow: bool,
    /// Si detiene a un tanque. Las piedras sueltas quedan bajo las orugas y los arbustos se aplastan.
    solid: bool,
    growth: Growth,
}

#[derive(Clone, Copy, PartialEq)]
enum Growth {
    /// Piedra: se inclina con el suelo y se reparte por todos lados.
    Mineral,
    /// Hojas recortadas en la textura.
    Shrub,
    /// Crece en manchones tupidos, como los que rodeaban las chacras de Sidi Bou Zid, y falta en el resto.
    Cactus,
}

const KINDS: [Kind; 6] = [
    Kind {
        name: "boulder_a",
        variants: 1,
        cell: 38.0,
        density: 0.20,
        scale: (0.5, 1.5),
        view_distance: 1200.0,
        casts_shadow: true,
        solid: true,
        growth: Growth::Mineral,
    },
    Kind {
        name: "boulder_b",
        variants: 1,
        cell: 21.0,
        density: 0.22,
        scale: (0.6, 2.2),
        view_distance: 700.0,
        casts_shadow: true,
        solid: true,
        growth: Growth::Mineral,
    },
    Kind {
        name: "rock",
        variants: 2,
        cell: 9.0,
        density: 0.28,
        scale: (0.5, 1.7),
        view_distance: 260.0,
        casts_shadow: true,
        solid: true,
        growth: Growth::Mineral,
    },
    Kind {
        name: "stone",
        variants: 5,
        cell: 3.2,
        density: 0.34,
        scale: (0.8, 2.2),
        view_distance: 70.0,
        casts_shadow: false,
        solid: false,
        growth: Growth::Mineral,
    },
    Kind {
        name: "shrub",
        variants: 4,
        cell: 5.5,
        density: 0.50,
        scale: (0.30, 0.80),
        view_distance: 170.0,
        casts_shadow: true,
        solid: false,
        growth: Growth::Shrub,
    },
    Kind {
        name: "cactus",
        variants: 4,
        cell: 5.0,
        density: 0.55,
        scale: (0.75, 1.35),
        view_distance: 600.0,
        casts_shadow: true,
        solid: false,
        growth: Growth::Cactus,
    },
];

/// Desde cuántos metros las chumberas usan su versión liviana.
const CACTUS_DETAIL: f32 = 40.0;

/// Zonas sin objetos: (centro, radio). Ahí se colocan los tanques.
#[derive(Resource, Default)]
pub struct Clearings(pub Vec<(Vec2, f32)>);

#[derive(Resource)]
struct ScatterAssets([Handle<Gltf>; 2]);

pub struct ScatterPlugin;

impl Plugin for ScatterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Clearings>()
            .add_systems(Startup, |mut commands: Commands, assets: Res<AssetServer>| {
                commands
                    .insert_resource(ScatterAssets(["scatter", "cactus"].map(|file| assets.load(format!("models/{file}.glb")))));
            })
            .init_resource::<Shrubs>()
            .add_systems(Update, (spawn_scatter.run_if(resource_exists::<ScatterAssets>), crush_shrubs));
    }
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn spawn_scatter(
    mut commands: Commands,
    models: Res<ScatterAssets>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
    mut shrubs: ResMut<Shrubs>,
    terrain: Res<Terrain>,
    clearings: Res<Clearings>,
    assets: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Se espera a tener los dos.
    let [Some(props), Some(cacti)] = models.0.each_ref().map(|handle| gltfs.get(handle)) else { return };
    for (index, kind) in KINDS.iter().enumerate() {
        let seed = 7000 + 100 * index as u32;
        let plant = kind.growth != Growth::Mineral;
        let foliage = kind.growth == Growth::Shrub;
        let gltf = if kind.growth == Growth::Cactus { cacti } else { props };
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(assets.load(format!("textures/terrain/scatter_{}_color.ktx2", kind.name))),
            normal_map_texture: Some(load_linear(&assets, format!("textures/terrain/scatter_{}_normal.ktx2", kind.name))),
            perceptual_roughness: 0.92,
            reflectance: 0.25,
            alpha_mode: if foliage { AlphaMode::Mask(0.45) } else { AlphaMode::Opaque },
            double_sided: foliage,
            cull_mode: if foliage { None } else { Some(Face::Back) },
            ..default()
        });
        let variants: Vec<_> = (0..kind.variants)
            .filter_map(|i| {
                let piece = |suffix| {
                    let mesh = gltf.named_meshes.get(format!("{}_{i}{suffix}", kind.name).as_str())?;
                    Some(gltf_meshes.get(mesh)?.primitives[0].mesh.clone())
                };
                let handle = piece("")?;
                let collider = if kind.solid { convex_hull(meshes.get(&handle)?) } else { None };
                Some((handle, piece("_lod1"), collider))
            })
            .collect();
        if variants.is_empty() {
            warn!("faltan piezas de {} en los modelos", kind.name);
            continue;
        }
        // Una sola distancia por tipo: la GPU admite una cantidad limitada de rangos distintos.
        let far = kind.view_distance;
        let range = VisibilityRange { start_margin: 0.0..0.0, end_margin: far * 0.85..far, use_aabb: false };
        let cells = (SIZE / kind.cell) as i32;
        let mut count = 0;
        for i in 0..cells {
            for j in 0..cells {
                let random = |salt| hash(i, j, seed + salt);
                let x = (i as f32 + random(0)) * kind.cell - SIZE / 2.0;
                let z = (j as f32 + random(1)) * kind.cell - SIZE / 2.0;
                // Se agrupan en manchones en vez de repartirse parejo.
                let patches = fbm(x / 75.0, z / 75.0, 3, 300 + index as u32);
                let clump = match kind.growth {
                    Growth::Cactus => (patches * 6.0 - 1.9).clamp(0.0, 1.0),
                    _ => (patches * 1.9 + 0.5).clamp(0.05, 1.0),
                };
                if random(2) > kind.density * clump || clearings.0.iter().any(|(c, r)| c.distance(Vec2::new(x, z)) < *r) {
                    continue;
                }
                let size = kind.scale.0 + (kind.scale.1 - kind.scale.0) * random(3).powi(2);
                let mut transform = terrain.resting_transform(x, z, random(4) * std::f32::consts::TAU, 0.6);
                if plant {
                    transform.rotation = Quat::from_rotation_y(random(4) * std::f32::consts::TAU);
                }
                // Semienterradas en la arena.
                transform.translation.y -= size * if plant { 0.05 } else { 0.03 + 0.12 * random(5) };
                transform.scale = Vec3::splat(size);
                let (mesh, light, collider) = variants[(random(6) * variants.len() as f32) as usize % variants.len()].clone();
                let mut entity = commands.spawn((Mesh3d(mesh), MeshMaterial3d(material.clone()), transform, range.clone()));
                if let Some(light) = light {
                    entity.insert(VisibilityRange::abrupt(0.0, CACTUS_DETAIL));
                    let range = VisibilityRange { start_margin: CACTUS_DETAIL..CACTUS_DETAIL, ..range.clone() };
                    entity.with_child((Mesh3d(light), MeshMaterial3d(material.clone()), range));
                }
                if !kind.casts_shadow {
                    entity.insert(NotShadowCaster);
                }
                if let Some(collider) = collider {
                    entity.insert((Rock, RigidBody::Static, collider, ground_layers(), Friction::new(0.5)));
                }
                if plant {
                    let reach = if foliage { 0.0 } else { 0.5 * size };
                    let shrub = (entity.id(), transform.translation, reach);
                    shrubs.0.entry(shrub_cell(transform.translation)).or_default().push(shrub);
                }
                count += 1;
            }
        }
        info!("{}: {count} instancias", kind.name);
    }
    commands.remove_resource::<ScatterAssets>();
}

fn convex_hull(mesh: &Mesh) -> Option<Collider> {
    let points = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    Collider::convex_hull(&points.iter().map(|&p| p.into()).collect::<Vec<_>>())
}

/// Roca sólida.
#[derive(Component)]
pub struct Rock;

/// Arbustos y chumberas en pie, con lo que sobresalen, agrupados en celdas para encontrarlos rápido.
#[derive(Resource, Default)]
struct Shrubs(HashMap<IVec2, Vec<(Entity, Vec3, f32)>>);

const SHRUB_CELL: f32 = 4.0;

fn shrub_cell(position: Vec3) -> IVec2 {
    (position.xz() / SHRUB_CELL).floor().as_ivec2()
}

/// Aplasta las plantas que quedan debajo de un tanque.
fn crush_shrubs(
    mut shrubs: ResMut<Shrubs>,
    tanks: Query<(&Transform, &Tank, &VehicleState)>,
    mut transforms: Query<&mut Transform, Without<Tank>>,
) {
    for (tank, Tank(spec), state) in &tanks {
        if state.motion.tracks.iter().all(|speed| speed.abs() < 0.05) {
            continue;
        }
        let half = Vec2::new(spec.inertia_box.0, spec.inertia_box.2) * 0.55;
        let center = shrub_cell(tank.translation);
        for offset in (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))) {
            let Some(cell) = shrubs.0.get_mut(&(center + offset)) else { continue };
            cell.retain(|&(entity, position, reach)| {
                let local = tank.rotation.inverse() * (position - tank.translation);
                let hit = local.x.abs() < half.x + reach && local.z.abs() < half.y + reach && local.y.abs() < 1.5;
                if hit && let Ok(mut transform) = transforms.get_mut(entity) {
                    transform.scale.y *= 0.12;
                }
                !hit
            });
        }
    }
}
