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

use map::{Growth, KINDS, sow};

use crate::{
    instruments::Reflector,
    physics::ground_layers,
    terrain::{Terrain, load_linear},
    vehicle::{Tank, VehicleState},
    world::{LayOut, Scenario, Scenery},
};

/// Desde cuántos metros las chumberas usan su versión liviana.
const CACTUS_DETAIL: f32 = 40.0;

#[derive(Resource)]
struct ScatterAssets([Handle<Gltf>; 2]);

/// Todavía no se repartieron las plantas y las rocas de este mapa.
#[derive(Resource)]
pub struct Unsown;

pub struct ScatterPlugin;

impl Plugin for ScatterPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, |mut commands: Commands, assets: Res<AssetServer>| {
            commands.insert_resource(ScatterAssets(["scatter", "cactus"].map(|file| assets.load(format!("models/{file}.glb")))));
        })
        .init_resource::<Shrubs>()
        .add_systems(LayOut, |mut commands: Commands, mut shrubs: ResMut<Shrubs>| {
            shrubs.0.clear();
            commands.insert_resource(Unsown);
        })
        .add_systems(Update, (spawn_scatter.run_if(resource_exists::<Unsown>), crush_shrubs));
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
    scenario: Res<Scenario>,
    assets: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    // Se conservan de un mapa a otro: así las texturas no se leen de nuevo.
    mut looks: Local<Vec<Handle<StandardMaterial>>>,
) {
    // Se espera a tener los dos.
    let [Some(props), Some(cacti)] = models.0.each_ref().map(|handle| gltfs.get(handle)) else { return };
    let clearings = scenario.0.clearings();
    for (index, kind) in KINDS.iter().enumerate() {
        let plant = kind.growth != Growth::Mineral;
        let foliage = kind.growth == Growth::Shrub;
        let gltf = if kind.growth == Growth::Cactus { cacti } else { props };
        let look = || StandardMaterial {
            base_color_texture: Some(assets.load(format!("textures/terrain/scatter_{}_color.ktx2", kind.name))),
            normal_map_texture: Some(load_linear(&assets, format!("textures/terrain/scatter_{}_normal.ktx2", kind.name))),
            perceptual_roughness: 0.92,
            reflectance: 0.25,
            alpha_mode: if foliage { AlphaMode::Mask(0.45) } else { AlphaMode::Opaque },
            double_sided: foliage,
            cull_mode: if foliage { None } else { Some(Face::Back) },
            ..default()
        };
        if looks.len() == index {
            looks.push(materials.add(look()));
        }
        let material = &looks[index];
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
        let sprouts = sow(&terrain, index, &clearings);
        for sprout in &sprouts {
            let size = sprout.size;
            let mut transform = terrain.resting_transform(sprout.at.x, sprout.at.y, sprout.yaw, 0.6);
            if plant {
                transform.rotation = Quat::from_rotation_y(sprout.yaw);
            }
            transform.translation.y -= sprout.sink;
            transform.scale = Vec3::splat(size);
            let (mesh, light, collider) = variants[sprout.variant % variants.len()].clone();
            let mut entity = commands.spawn((Scenery, Mesh3d(mesh), MeshMaterial3d(material.clone()), transform, range.clone()));
            if let Some(light) = light {
                entity.insert(VisibilityRange::abrupt(0.0, CACTUS_DETAIL));
                let range = VisibilityRange { start_margin: CACTUS_DETAIL..CACTUS_DETAIL, ..range.clone() };
                entity.with_child((Mesh3d(light), MeshMaterial3d(material.clone()), range));
            }
            if !kind.casts_shadow {
                entity.insert(NotShadowCaster);
            }
            if let Some(collider) = collider {
                entity.insert((Rock, Reflector, RigidBody::Static, collider, ground_layers(), Friction::new(0.5)));
            }
            if plant {
                let reach = if foliage { 0.0 } else { 0.5 * size };
                let shrub = (entity.id(), transform.translation, reach);
                shrubs.0.entry(shrub_cell(transform.translation)).or_default().push(shrub);
            }
        }
        info!("{}: {} instancias", kind.name, sprouts.len());
    }
    commands.remove_resource::<Unsown>();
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
pub struct Shrubs(HashMap<IVec2, Vec<(Entity, Vec3, f32)>>);

impl Shrubs {
    /// Si una chumbera en pie tapa la vista entre dos puntos. Los arbustos son bajos y ralos: no tapan.
    pub fn hide(&self, from: Vec3, to: Vec3) -> bool {
        let way = to - from;
        let level = way.xz().length();
        let Some(ahead) = way.xz().try_normalize() else { return false };
        let steps = (level / STRIDE).ceil() as usize;
        (0..=steps).any(|step| {
            let along = (step as f32 * STRIDE).min(level);
            let at = from + way * (along / level);
            // Una planta de la celda de al lado también puede asomar.
            [-1.2, 0.0, 1.2].into_iter().any(|side| {
                let cell = shrub_cell(at + (ahead.perp() * side).extend(0.0).xzy());
                self.0.get(&cell).into_iter().flatten().any(|&(_, plant, reach)| {
                    let offset = (plant - from).xz();
                    let passing = offset.dot(ahead);
                    let height = from.y + way.y * (passing / level) - plant.y;
                    // La planta tiene más o menos 1,5 m de alto y 1 m de radio por cada unidad de tamaño, y `reach` es la mitad.
                    reach > 0.0
                        && (0.0..level).contains(&passing)
                        && offset.perp_dot(ahead).abs() < 1.8 * reach
                        && height < 2.9 * reach
                })
            })
        })
    }
}

/// Separación de los puntos en los que se busca, en metros.
const STRIDE: f32 = 3.0;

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
