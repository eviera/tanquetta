//! El pueblo: casas, tapias y lo que hay en la calle, con sus choques y sus luces de noche. El trazado sale de `map::town`.

mod house;
mod props;
mod shape;

use avian3d::prelude::*;
use bevy::{
    camera::visibility::VisibilityRange,
    pbr::{ExtendedMaterial, MaterialExtension},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
    tasks::ComputeTaskPool,
};
use map::town::{Building, FOUNTAIN, Fence, Footprint, Purpose, Thing, Trade};

use crate::{
    instruments::Reflector,
    physics::ground_layers,
    scatter::{Shrubs, uproot},
    sky::Daylight,
    terrain::{Terrain, load_linear},
    world::{LayOut, Scenery},
};
use shape::{Paint, Shape, Stuff, bare, paint};

type TownMaterial = ExtendedMaterial<StandardMaterial, TownLayers>;

/// Todo el pueblo usa un solo material: las texturas van apiladas y cada vértice dice cuál le toca.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
struct TownLayers {
    #[texture(100, dimension = "2d_array")]
    #[sampler(101)]
    color: Handle<Image>,
    #[texture(102, dimension = "2d_array")]
    normal: Handle<Image>,
    #[texture(103)]
    signs: Handle<Image>,
    #[uniform(104)]
    evening: Evening,
}

/// Cuánto se nota la luz de las ventanas, de 0 a 1.
#[derive(ShaderType, Debug, Clone, Copy, Default)]
struct Evening {
    lit: f32,
    _pad: Vec3,
}

impl MaterialExtension for TownLayers {
    fn fragment_shader() -> ShaderRef {
        "shaders/building.wesl".into()
    }
}

/// Paredes de piedra o ladrillo: casas, tapias y la fuente.
#[derive(Component)]
pub struct Masonry;

/// Una luz que se prende de noche, con su potencia y su alcance en metros.
#[derive(Component)]
struct Lantern(f32, f32);

/// Desde esta distancia las casas se dibujan simplificadas, en metros.
const PLAIN: f32 = 120.0;

const WARM: Color = Color::linear_rgb(1.0, 0.60, 0.27);

pub struct TownPlugin;

impl Plugin for TownPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<TownMaterial>::default())
            .add_systems(LayOut, spawn_town.after(uproot))
            .add_systems(Update, light_lanterns);
    }
}

fn spawn_town(
    mut commands: Commands,
    terrain: Res<Terrain>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TownMaterial>>,
    mut shrubs: ResMut<Shrubs>,
) {
    let Some(town) = terrain.town() else { return };
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial { reflectance: 0.3, ..default() },
        extension: TownLayers {
            color: assets.load("textures/town/house_color.ktx2"),
            normal: load_linear(&assets, "textures/town/house_normal.ktx2".into()),
            signs: assets.load("textures/town/signs.ktx2"),
            evening: Evening::default(),
        },
    });
    commands.spawn_batch(solids(&terrain).into_iter().map(|body| (Scenery, body)).collect::<Vec<_>>());

    let shapes = ComputeTaskPool::get().scope(|scope| {
        for house in &town.buildings {
            scope.spawn(async move { [false, true].map(|coarse| house::build(house, coarse)) });
        }
    });
    let triangles = [0, 1].map(|i| shapes.iter().map(|shape| shape[i].triangles()).sum::<usize>() / 1000);
    for (house, [shape, simple]) in town.buildings.iter().zip(shapes) {
        let place = stand(&terrain, &house.footprint(), house.front);
        let mut entity = commands.spawn((Scenery, Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(material.clone()), place));
        if !matches!(house.purpose, Purpose::Church | Purpose::TownHall) {
            entity.insert(VisibilityRange::abrupt(0.0, PLAIN));
            let range = VisibilityRange::abrupt(PLAIN, 1.0e6);
            entity.with_child((Mesh3d(meshes.add(simple.mesh())), MeshMaterial3d(material.clone()), range));
        }
        // La luz que sale de los negocios abiertos y alumbra la vereda.
        if matches!(house.purpose, Purpose::Shop(Trade::Cafe | Trade::Hotel | Trade::Bakery | Trade::Grocer)) {
            entity.with_child((Lantern(1.6e6, 13.0), Transform::from_xyz(0.0, 2.0, house.depth / 2.0 + 1.6)));
        }
    }
    let [full, simple] = triangles;
    info!("{} casas, {} tapias, {full} mil triángulos; de lejos, {simple} mil", town.buildings.len(), town.fences.len());

    for fence in &town.fences {
        for (shape, _, place) in fence_pieces(&terrain, fence) {
            commands.spawn((Scenery, Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(material.clone()), place));
        }
    }

    let mut models: HashMap<(usize, u32), Handle<Mesh>> = HashMap::default();
    for prop in &town.props {
        let variant = prop.seed % props::VARIANTS;
        let key = (prop.thing as usize, variant);
        if !models.contains_key(&key) {
            let Some(shape) = props::build(prop.thing, variant) else { continue };
            models.insert(key, meshes.add(shape.mesh()));
        }
        let at = Vec3::new(prop.at.x, terrain.surface(prop.at.x, prop.at.y) - 0.02, prop.at.y);
        let place = Transform::from_translation(at)
            .with_rotation(Quat::from_rotation_y(prop.front.x.atan2(prop.front.y)))
            .with_scale(Vec3::splat(prop.size));
        let look = (Mesh3d(models[&key].clone()), MeshMaterial3d(material.clone()));
        // De lejos no llegan a verse los barriles ni las mesas.
        let far = if matches!(prop.thing, Thing::Fountain | Thing::Lamp | Thing::Hay) { 420.0 } else { 160.0 };
        let mut entity = commands.spawn((Scenery, look, place, VisibilityRange::abrupt(0.0, far)));
        match prop.thing {
            Thing::Fountain => {}
            Thing::Lamp => {
                entity.with_child((Lantern(2.6e6, 24.0), Transform::from_xyz(0.0, props::LANTERN, 0.0)));
                shrubs.add(entity.id(), at, 0.12, true);
            }
            Thing::Hay => shrubs.add(entity.id(), at, 1.3, false),
            _ => shrubs.add(entity.id(), at, 0.35, false),
        }
    }
}

type Body = (Collider, Transform, Masonry, Reflector, RigidBody, CollisionLayers, Friction);

/// Lo que frena tanques, tiros, miradas y pulsos del radar: casas, tapias y la fuente.
pub fn solids(terrain: &Terrain) -> Vec<Body> {
    let Some(town) = terrain.town() else { return Vec::new() };
    let mut shapes = Vec::new();
    for house in &town.buildings {
        let place = stand(terrain, &house.footprint(), house.front);
        shapes.extend(body(house).map(|shape| (shape, place)));
        if let Some((plan, tall)) = house.tower() {
            let up = tall / 2.0 - house::FOUNDATION / 2.0;
            let out = house.depth / 2.0 - plan.half.y + 0.25;
            let side = 2.0 * plan.half.x + 0.5;
            let tower = Collider::cuboid(side, tall + house::FOUNDATION, side);
            shapes.push((tower, place * Transform::from_xyz(0.0, up, out)));
        }
    }
    for fence in &town.fences {
        let pieces = fence_pieces(terrain, fence).into_iter();
        shapes.extend(pieces.map(|(_, size, place)| (Collider::cuboid(size.x, size.y, size.z), place)));
    }
    for fountain in town.props.iter().filter(|prop| prop.thing == Thing::Fountain) {
        let at = Vec3::new(fountain.at.x, terrain.surface(fountain.at.x, fountain.at.y), fountain.at.y);
        shapes.push((Collider::cylinder(FOUNTAIN, 1.9), Transform::from_translation(at)));
    }
    // Con poco roce: un tanque que las toca de costado raspa y sigue.
    let solid = |(shape, place)| (shape, place, Masonry, Reflector, RigidBody::Static, ground_layers(), Friction::new(0.25));
    shapes.into_iter().map(solid).collect()
}

/// Dónde se apoya una casa: a la altura del suelo del frente, para que la puerta no quede enterrada.
fn stand(terrain: &Terrain, plan: &Footprint, front: Vec2) -> Transform {
    let edge = |t: f32| plan.at + plan.along * plan.half.x * t + front * (plan.half.y + 0.2);
    let level = [-1.0, -0.5, 0.0, 0.5, 1.0].map(|t| terrain.surface(edge(t).x, edge(t).y)).into_iter().fold(f32::MIN, f32::max);
    Transform::from_xyz(plan.at.x, level, plan.at.y).with_rotation(Quat::from_rotation_y(front.x.atan2(front.y)))
}

/// La forma sólida de una casa: paredes y techo, sin aleros.
fn body(house: &Building) -> Option<Collider> {
    let (x, z) = (house.width / 2.0, house.depth / 2.0);
    let (eaves, ridge) = (house.eaves(), house.ridge());
    let crest = match house.roof {
        map::town::Roof::Gable => Vec2::new(x, 0.0),
        map::town::Roof::GableFront => Vec2::new(0.0, z),
        map::town::Roof::Hip => Vec2::new((x - z).max(0.0), 0.0),
    };
    let mut points = vec![Vec3::new(crest.x, ridge, crest.y), Vec3::new(-crest.x, ridge, -crest.y)];
    for (i, k) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        points.extend([-house::FOUNDATION, eaves].map(|y| Vec3::new(i * x, y, k * z)));
    }
    Collider::convex_hull(&points)
}

/// Una tapia, en tramos cortos que siguen al suelo: la malla, el tamaño de la caja sólida y dónde va.
fn fence_pieces(terrain: &Terrain, fence: &Fence) -> Vec<(Shape, Vec3, Transform)> {
    let plan = fence.footprint();
    let (long, half) = (2.0 * plan.half.x, Fence::THICK / 2.0);
    let count = (long / 4.0).ceil().max(1.0);
    let step = long / count;
    let turn = Quat::from_rotation_y((-plan.along.y).atan2(plan.along.x));
    (0..count as usize)
        .map(|i| {
            let at = fence.from + plan.along * step * (i as f32 + 0.5);
            let ground = [-0.5, 0.0, 0.5].map(|t| {
                let p = at + plan.along * step * t;
                terrain.surface(p.x, p.y)
            });
            let level = ground.into_iter().fold(f32::MIN, f32::max);
            let (tall, deep) = (fence.height, 1.0);
            let mut shape = Shape::default();
            let (x, look) = (step / 2.0, bare(Stuff::Rubble));
            // El origen queda en el medio de la caja, igual que el del choque.
            let middle = (tall - deep) / 2.0;
            shape.block(Vec3::new(-x, -deep - middle, -half), Vec3::new(x, tall - middle, half), look);
            let cap = Paint { tint: [0.84, 0.82, 0.78], ..paint(Stuff::Ashlar, [1.0; 3]) };
            shape.block(Vec3::new(-x, tall - middle, -half - 0.05), Vec3::new(x, tall - middle + 0.09, half + 0.05), cap);
            let place = Transform::from_xyz(at.x, level + middle, at.y).with_rotation(turn);
            (shape, Vec3::new(step, tall + deep, Fence::THICK), place)
        })
        .collect()
}

/// Prende las ventanas y los faroles según la hora.
fn light_lanterns(
    mut commands: Commands,
    daylight: Res<Daylight>,
    fresh: Query<(), Added<Lantern>>,
    lanterns: Query<(Entity, &Lantern)>,
    mut materials: ResMut<Assets<TownMaterial>>,
) {
    if fresh.is_empty() && !daylight.is_changed() {
        return;
    }
    let lit = daylight.night;
    for (entity, &Lantern(power, range)) in &lanterns {
        if lit > 0.05 {
            commands.entity(entity).insert(PointLight {
                color: WARM,
                intensity: power * lit,
                range,
                radius: 0.15,
                shadow_maps_enabled: false,
                ..default()
            });
        } else {
            commands.entity(entity).remove::<PointLight>();
        }
    }
    let ids: Vec<_> = materials.ids().collect();
    for id in ids {
        if let Some(mut material) = materials.get_mut(id) {
            material.extension.evening.lit = lit;
        }
    }
}
