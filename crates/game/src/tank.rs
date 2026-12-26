//! Tanques: carga de los modelos y sus materiales.
//!
//! Los `.glb` traen piezas con nombre (`Hull`, `Turret`, `Gun`, `Track_L`, `Wheel_R0`…), cada una con su eje de
//! giro, y materiales sin texturas. Las texturas KTX2 se asignan acá según el nombre del material.

use std::sync::Arc;

use armor::Armor;
use avian3d::prelude::*;
use bevy::{
    gltf::GltfMaterialName,
    platform::collections::HashMap,
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot},
};

use crate::{
    damage::Damage,
    physics::ground_layers,
    terrain::load_linear,
    vehicle::{spawn_body, spec::TankSpec},
    weapons::Armament,
};

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum TankModel {
    PanzerII,
    Sherman,
    ShermanWreck,
}

impl TankModel {
    fn file(self) -> &'static str {
        match self {
            Self::PanzerII => "panzer_ii",
            Self::Sherman => "sherman",
            Self::ShermanWreck => "sherman_wreck",
        }
    }

    /// Cuánto se hunde en la arena, en metros. La carcasa perdió las orugas y descansa sobre lo que queda.
    pub fn sinkage(self) -> f32 {
        if self == Self::ShermanWreck { 0.24 } else { 0.0 }
    }

    /// Distancia, en metros, sobre la que se promedia la pendiente para apoyarlo.
    pub fn footprint(self) -> f32 {
        if self == Self::PanzerII { 1.4 } else { 1.8 }
    }
}

pub struct TankPlugin;

impl Plugin for TankPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TankMaterials>()
            .insert_resource(TankSpecs { panzer: Arc::new(TankSpec::panzer_ii()), sherman: Arc::new(TankSpec::sherman()) })
            .add_systems(Startup, |mut commands: Commands, assets: Res<AssetServer>| {
                let models = [TankModel::PanzerII, TankModel::Sherman, TankModel::ShermanWreck];
                commands.insert_resource(Models(models.map(|model| scene(&assets, model)).to_vec()));
            })
            .add_systems(Update, apply_materials);
    }
}

/// Modelos siempre cargados, para que al empezar de nuevo los tanques aparezcan enseguida.
#[derive(Resource)]
struct Models(#[expect(dead_code, reason = "solo los mantiene en memoria")] Vec<Handle<WorldAsset>>);

fn scene(assets: &AssetServer, model: TankModel) -> Handle<WorldAsset> {
    assets.load(GltfAssetLabel::Scene(0).from_asset(format!("models/{}.glb", model.file())))
}

/// Fichas compartidas por todos los tanques del mismo modelo.
#[derive(Resource)]
pub struct TankSpecs {
    panzer: Arc<TankSpec>,
    sherman: Arc<TankSpec>,
}

#[derive(Resource, Default)]
struct TankMaterials(HashMap<String, Handle<StandardMaterial>>);

/// Coloca un tanque entero: cuerpo físico y modelo.
pub fn spawn(
    commands: &mut Commands,
    assets: &AssetServer,
    specs: &TankSpecs,
    model: TankModel,
    place: Transform,
    turret: f32,
) -> Entity {
    let scene = WorldAssetRoot(scene(assets, model));
    let entity = match model {
        TankModel::PanzerII => spawn_body(commands, specs.panzer.clone(), place, turret),
        TankModel::Sherman => spawn_body(commands, specs.sherman.clone(), place, turret),
        // La carcasa ya no se mueve: es un obstáculo más, con la forma del Sherman sin orugas.
        TankModel::ShermanWreck => {
            let sherman = &specs.sherman;
            let turret = Transform::from_translation(sherman.turret.pivot.into());
            commands
                .spawn((
                    Name::new(model.file()),
                    RigidBody::Static,
                    sherman.hull_collider(),
                    ground_layers(),
                    Friction::new(0.5),
                    place,
                ))
                .with_child((sherman.turret.shape.collider(), ground_layers(), turret))
                .id()
        }
    };
    commands.entity(entity).insert((model, scene));
    if model == TankModel::PanzerII {
        commands.entity(entity).insert((Armament::panzer_ii(), Damage::new(Arc::new(Armor::panzer_ii()))));
    }
    if model == TankModel::Sherman {
        commands.entity(entity).insert(Damage::new(Arc::new(Armor::sherman())));
    }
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
