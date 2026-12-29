//! Rocas, piedras, arbustos, chumberas, setos y árboles repartidos por el terreno.

use avian3d::prelude::*;
use bevy::{
    camera::visibility::VisibilityRange,
    gltf::{Gltf, GltfMesh},
    light::NotShadowCaster,
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::Face,
};

use map::{Growth, KINDS, Kind, sow};

use crate::{
    instruments::Reflector,
    physics::ground_layers,
    terrain::{Terrain, load_linear},
    vehicle::{Tank, VehicleState},
    world::{LayOut, Scenario, Scenery},
};

/// Desde cuántos metros una planta usa su versión liviana.
fn detail(kind: &Kind) -> f32 {
    match kind.growth {
        Growth::Tree if kind.falls() => 90.0,
        Growth::Hedge => 55.0,
        _ => 40.0,
    }
}

/// Los modelos: rocas y arbustos secos, chumberas, y árboles y setos.
#[derive(Resource)]
struct ScatterAssets([Handle<Gltf>; 3]);

/// Todavía no se repartieron las plantas y las rocas de este mapa.
#[derive(Resource)]
pub struct Unsown;

pub struct ScatterPlugin;

impl Plugin for ScatterPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, |mut commands: Commands, assets: Res<AssetServer>| {
            commands.insert_resource(ScatterAssets(
                ["scatter", "cactus", "trees"].map(|file| assets.load(format!("models/{file}.glb"))),
            ));
        })
        .init_resource::<Shrubs>()
        .add_systems(LayOut, uproot)
        .add_systems(Update, (spawn_scatter.run_if(resource_exists::<Unsown>), crush_shrubs, fall));
    }
}

/// Se olvida de las plantas del mapa anterior.
pub fn uproot(mut commands: Commands, mut shrubs: ResMut<Shrubs>) {
    shrubs.0.clear();
    commands.insert_resource(Unsown);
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
    // Se espera a tener todos.
    let [Some(props), Some(cacti), Some(trees)] = models.0.each_ref().map(|handle| gltfs.get(handle)) else { return };
    let clearings = scenario.0.clearings();
    for (index, kind) in KINDS.iter().enumerate() {
        let plant = kind.growth != Growth::Mineral;
        let leafy = matches!(kind.growth, Growth::Tree | Growth::Hedge);
        let foliage = leafy || kind.growth == Growth::Shrub;
        let gltf = match kind.growth {
            Growth::Cactus => cacti,
            _ if leafy => trees,
            _ => props,
        };
        let skin = if leafy { "foliage".to_owned() } else { format!("scatter_{}", kind.name) };
        let look = || StandardMaterial {
            base_color_texture: Some(assets.load(format!("textures/terrain/{skin}_color.ktx2"))),
            normal_map_texture: Some(load_linear(&assets, format!("textures/terrain/{skin}_normal.ktx2"))),
            perceptual_roughness: 0.92,
            reflectance: 0.25,
            alpha_mode: if foliage { AlphaMode::Mask(0.45) } else { AlphaMode::Opaque },
            // La copa de un árbol recibe la luz como una masa redonda, también en el revés de cada rama.
            double_sided: foliage && !leafy,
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
        if sprouts.is_empty() {
            continue;
        }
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
                let near = detail(kind);
                entity.insert(VisibilityRange::abrupt(0.0, near));
                let range = VisibilityRange { start_margin: near..near, ..range.clone() };
                entity.with_child((Mesh3d(light), MeshMaterial3d(material.clone()), range));
            }
            if !kind.casts_shadow {
                entity.insert(NotShadowCaster);
            }
            if let Some(collider) = collider {
                entity.insert((Rock, Reflector, RigidBody::Static, collider, ground_layers(), Friction::new(0.5)));
            }
            if plant {
                let (reach, cover) = match kind.growth {
                    // Más o menos 1,5 m de alto y 1 m de radio por cada unidad de tamaño.
                    Growth::Cactus => (0.5 * size, Vec2::new(0.9, 1.45) * size),
                    Growth::Hedge => (0.6 * size, Vec2::new(1.5, 2.6) * size),
                    _ => (0.0, Vec2::ZERO),
                };
                let plant = Plant { entity: entity.id(), at: transform.translation, reach, cover, falls: kind.falls() };
                shrubs.0.entry(shrub_cell(plant.at)).or_default().push(plant);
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

/// Una planta en pie.
struct Plant {
    entity: Entity,
    at: Vec3,
    /// Hasta dónde la toca un tanque, desde el tallo.
    reach: f32,
    /// Radio y alto de lo que tapa la vista.
    cover: Vec2,
    /// Es un árbol: se cae entero.
    falls: bool,
}

/// Las plantas en pie, agrupadas en celdas para encontrarlas rápido.
#[derive(Resource, Default)]
pub struct Shrubs(HashMap<IVec2, Vec<Plant>>);

impl Shrubs {
    /// Suma algo suelto que un tanque voltea (`falls`) o aplasta.
    pub fn add(&mut self, entity: Entity, at: Vec3, reach: f32, falls: bool) {
        self.0.entry(shrub_cell(at)).or_default().push(Plant { entity, at, reach, cover: Vec2::ZERO, falls });
    }

    /// Si una chumbera o un seto en pie tapan la vista entre dos puntos. Los arbustos son bajos y ralos, y a los árboles se les ve el
    /// tronco: no tapan.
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
                self.0.get(&cell).into_iter().flatten().any(|plant| {
                    let offset = (plant.at - from).xz();
                    let passing = offset.dot(ahead);
                    let height = from.y + way.y * (passing / level) - plant.at.y;
                    (0.0..level).contains(&passing) && offset.perp_dot(ahead).abs() < plant.cover.x && height < plant.cover.y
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
    mut commands: Commands,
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
            cell.retain(|plant| {
                let local = tank.rotation.inverse() * (plant.at - tank.translation);
                let hit = local.x.abs() < half.x + plant.reach && local.z.abs() < half.y + plant.reach && local.y.abs() < 1.5;
                if hit && plant.falls {
                    commands.entity(plant.entity).insert(Falling::away(tank, state.motion.tracks.iter().sum::<f32>(), 1.45));
                } else if hit && let Ok(mut transform) = transforms.get_mut(plant.entity) {
                    transform.scale.y *= 0.12;
                }
                !hit
            });
        }
    }
}

/// Algo alto que un tanque se llevó por delante: gira alrededor del pie hasta quedar en el suelo.
#[derive(Component)]
pub struct Falling {
    axis: Vec3,
    turned: f32,
    speed: f32,
    /// Hasta dónde cae, en radianes.
    rest: f32,
}

impl Falling {
    /// Cae hacia donde va el tanque.
    pub fn away(tank: &Transform, speed: f32, rest: f32) -> Self {
        let ahead = tank.forward() * speed.signum();
        let axis = Vec3::Y.cross(ahead).normalize_or(Vec3::X);
        Self { axis, turned: 0.0, speed: 0.25 + 0.12 * speed.abs(), rest }
    }
}

fn fall(mut commands: Commands, time: Res<Time>, mut falling: Query<(Entity, &mut Falling, &mut Transform)>) {
    for (entity, mut fall, mut place) in &mut falling {
        // Un péndulo al revés: arranca despacio y termina de golpe.
        fall.speed += 3.2 * (fall.turned + 0.08).sin() * time.delta_secs();
        let step = (fall.speed * time.delta_secs()).min(fall.rest - fall.turned);
        place.rotate(Quat::from_axis_angle(fall.axis, step));
        fall.turned += step;
        if fall.turned >= fall.rest {
            commands.entity(entity).remove::<Falling>();
        }
    }
}
