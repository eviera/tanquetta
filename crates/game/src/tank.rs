//! Tanques: carga de los modelos y sus materiales.
//!
//! Los `.glb` traen piezas con nombre (`Hull`, `Turret`, `Gun`, `Track_L`, `Wheel_R0`…), cada una con su eje de
//! giro, y materiales sin texturas. Las texturas KTX2 se asignan acá según el nombre del material.

use std::sync::Arc;

use avian3d::prelude::*;
use bevy::{
    camera::visibility::VisibilityRange,
    gltf::{GltfMaterialName, GltfMesh, GltfMeshName},
    platform::collections::HashMap,
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot},
};

use map::Model;

use crate::{
    damage::marks::Mark,
    physics::ground_layers,
    terrain::load_linear,
    vehicle::{spawn_body, spec::TankSpec},
};

/// Qué tanque se ve, y si es una carcasa.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct TankModel {
    pub model: Model,
    pub wreck: bool,
}

impl TankModel {
    pub const fn new(model: Model) -> Self {
        Self { model, wreck: false }
    }

    pub const fn wreck(model: Model) -> Self {
        Self { model, wreck: true }
    }

    fn every() -> impl Iterator<Item = Self> {
        Model::ALL.into_iter().flat_map(|model| [Self::new(model), Self::wreck(model)])
    }

    fn file(self) -> &'static str {
        match (self.model, self.wreck) {
            (Model::PanzerII, _) => "panzer_ii",
            (Model::Tiger, _) => "tiger",
            (Model::Sherman, false) => "sherman",
            (Model::Sherman, true) => "sherman_wreck",
            (Model::Abrams, _) => "m1a2",
        }
    }

    /// Si su carcasa es un modelo aparte. Si no, es el mismo tanque, ennegrecido y con la torreta salida de lugar.
    pub fn has_own_wreck(self) -> bool {
        Self::new(self.model).file() != Self::wreck(self.model).file()
    }

    /// Cuánto se hunde en la arena, en metros. La carcasa del Sherman perdió las orugas y descansa sobre lo que queda.
    pub fn sinkage(self) -> f32 {
        if self.wreck && self.has_own_wreck() { 0.24 } else { 0.0 }
    }

    /// Distancia, en metros, sobre la que se promedia la pendiente para apoyarlo.
    pub fn footprint(self) -> f32 {
        match self.model {
            Model::PanzerII => 1.4,
            Model::Tiger => 1.9,
            Model::Sherman => 1.8,
            Model::Abrams => 2.4,
        }
    }
}

pub struct TankPlugin;

impl Plugin for TankPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TankMaterials>()
            .insert_resource(TankSpecs(Model::ALL.map(|model| (model, Arc::new(TankSpec::of(model)))).into()))
            .add_systems(Startup, |mut commands: Commands, assets: Res<AssetServer>| {
                commands.insert_resource(Models(TankModel::every().map(|model| scene(&assets, model)).collect()));
                let lods =
                    TankModel::every().map(|model| (model.file(), assets.load(format!("models/{}_lod.glb", model.file()))));
                commands.insert_resource(Lods(lods.collect()));
            })
            .add_systems(Update, (apply_materials, add_lods, keep_marked_detail).chain());
    }
}

/// Modelos siempre cargados, para que al empezar de nuevo los tanques aparezcan enseguida.
#[derive(Resource)]
pub struct Models(Vec<Handle<WorldAsset>>);

impl Models {
    pub fn loaded(&self, assets: &AssetServer) -> bool {
        self.0.iter().all(|model| assets.is_loaded_with_dependencies(model))
    }
}

pub fn scene(assets: &AssetServer, model: TankModel) -> Handle<WorldAsset> {
    assets.load(GltfAssetLabel::Scene(0).from_asset(format!("models/{}.glb", model.file())))
}

/// Archivos con las versiones livianas de cada modelo.
#[derive(Resource)]
struct Lods(Vec<(&'static str, Handle<Gltf>)>);

/// Hasta qué distancia se usan el modelo completo y el liviano, en metros; más lejos, el mínimo. Son generosas porque por la mira
/// todo se ve dos veces y media más cerca. El cambio es de golpe: fundirlos deja un punteado que se nota más.
const LOD_RANGES: [f32; 2] = [60.0, 180.0];

/// Pieza del modelo completo que ya tiene sus versiones livianas.
#[derive(Component)]
struct Detailed;

/// Versión liviana de una pieza. Es solo para mirar: los tiros se calculan siempre contra el modelo completo.
#[derive(Component)]
pub struct Simplified;

/// Le agrega a cada pieza sus versiones para cuando está lejos.
fn add_lods(
    mut commands: Commands,
    lods: Res<Lods>,
    gltfs: Res<Assets<Gltf>>,
    meshes: Res<Assets<GltfMesh>>,
    parts: Query<(Entity, &GltfMeshName, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>), Without<Detailed>>,
) {
    for (part, mesh, material, look) in &parts {
        // El nombre del material empieza con el del modelo; gana el más largo, porque «sherman» también encaja en la carcasa.
        let own = lods.0.iter().filter(|(model, _)| material.0.starts_with(model)).max_by_key(|(model, _)| model.len());
        let Some(gltf) = own.and_then(|(_, handle)| gltfs.get(handle)) else { continue };
        let light = |level: usize| {
            let mesh = meshes.get(gltf.named_meshes.get(format!("{}_lod{level}", mesh.0).as_str())?)?;
            let wanted = gltf.named_materials.get(material.0.as_str());
            mesh.primitives.iter().find(|primitive| primitive.material.as_ref() == wanted).map(|primitive| primitive.mesh.clone())
        };
        let [near, middle] = LOD_RANGES;
        commands.entity(part).insert(Detailed);
        // Sin las dos versiones, se queda con el modelo completo a cualquier distancia.
        let (Some(first), Some(second)) = (light(1), light(2)) else {
            warn!("faltan las versiones livianas de {} ({})", mesh.0, material.0);
            continue;
        };
        commands.entity(part).insert(VisibilityRange::abrupt(0.0, near));
        for (mesh, from, to) in [(first, near, middle), (second, middle, 1.0e6)] {
            let range = VisibilityRange::abrupt(from, to);
            commands.spawn((Simplified, Mesh3d(mesh), look.clone(), range, ChildOf(part)));
        }
    }
}

/// Una pieza con marcas de tiros conserva todo su detalle a cualquier distancia: las marcas siguen la chapa original, y sobre la
/// simplificada quedarían hundidas o en el aire.
fn keep_marked_detail(
    mut commands: Commands,
    marks: Query<&ChildOf, Added<Mark>>,
    parts: Query<&Children, With<Detailed>>,
    simplified: Query<(), With<Simplified>>,
) {
    for ChildOf(part) in &marks {
        let Ok(children) = parts.get(*part) else { continue };
        commands.entity(*part).remove::<VisibilityRange>();
        for child in children.iter().filter(|&child| simplified.contains(child)) {
            commands.entity(child).try_despawn();
        }
    }
}

/// Fichas compartidas por todos los tanques del mismo modelo.
#[derive(Resource)]
pub struct TankSpecs(HashMap<Model, Arc<TankSpec>>);

impl TankSpecs {
    pub fn of(&self, model: Model) -> &Arc<TankSpec> {
        &self.0[&model]
    }
}

#[derive(Resource, Default)]
pub struct TankMaterials(HashMap<String, Handle<StandardMaterial>>);

impl TankMaterials {
    /// Si ya están las texturas de todos los tanques de la escena.
    pub fn loaded(&self, assets: &AssetServer, materials: &Assets<StandardMaterial>) -> bool {
        !self.0.is_empty()
            && self.0.values().filter_map(|handle| materials.get(handle)).all(|material| {
                let textures = [&material.base_color_texture, &material.normal_map_texture, &material.metallic_roughness_texture];
                textures.into_iter().flatten().all(|texture| assets.is_loaded(texture))
            })
    }
}

/// Coloca un tanque: cuerpo físico y modelo. Las armas y el blindaje los pone `world`, según el mapa.
pub fn spawn(
    commands: &mut Commands,
    assets: &AssetServer,
    specs: &TankSpecs,
    model: TankModel,
    place: Transform,
    turret: f32,
) -> Entity {
    let scene = WorldAssetRoot(scene(assets, model));
    let spec = specs.of(model.model);
    let entity = if model.wreck {
        // La carcasa ya no se mueve: es un obstáculo más, con la forma del casco sin orugas.
        let turret = Transform::from_translation(spec.turret.pivot.into());
        commands
            .spawn((Name::new(model.file()), RigidBody::Static, spec.hull_collider(), ground_layers(), Friction::new(0.5), place))
            .with_child((spec.turret.shape.collider(), ground_layers(), turret))
            .id()
    } else {
        spawn_body(commands, spec.clone(), place, turret)
    };
    commands.entity(entity).insert((model, scene));
    entity
}

fn apply_materials(
    mut commands: Commands,
    parts: Query<(Entity, &GltfMaterialName), Added<GltfMaterialName>>,
    assets: Res<AssetServer>,
    mut cache: ResMut<TankMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, name) in &parts {
        let material = cache.0.entry(name.0.clone()).or_insert_with(|| {
            let orm = load_linear(&assets, format!("textures/tanks/{}_orm.ktx2", name.0));
            materials.add(StandardMaterial {
                base_color_texture: Some(assets.load(format!("textures/tanks/{}_color.ktx2", name.0))),
                normal_map_texture: Some(load_linear(&assets, format!("textures/tanks/{}_normal.ktx2", name.0))),
                metallic_roughness_texture: Some(orm.clone()),
                occlusion_texture: Some(orm),
                metallic: 1.0,
                perceptual_roughness: 1.0,
                ..default()
            })
        });
        commands.entity(entity).insert(MeshMaterial3d(material.clone()));
    }
}
