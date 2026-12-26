//! Tanques: carga de los modelos y sus materiales.
//!
//! Los `.glb` traen piezas con nombre (`Hull`, `Turret`, `Gun`, `Track_L`, `Wheel_R0`…), cada una con su eje de
//! giro, y materiales sin texturas. Las texturas KTX2 se asignan acá según el nombre del material.

use bevy::{gltf::GltfMaterialName, platform::collections::HashMap, prelude::*, world_serialization::WorldAssetRoot};

use crate::terrain::{Terrain, load_linear};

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

    /// Distancia, en metros, sobre la que se promedia la pendiente para apoyarlo.
    fn footprint(self) -> f32 {
        if self == Self::PanzerII { 1.4 } else { 1.8 }
    }
}

pub struct TankPlugin;

impl Plugin for TankPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TankMaterials>().add_systems(Update, apply_materials);
    }
}

#[derive(Resource, Default)]
struct TankMaterials(HashMap<String, Handle<StandardMaterial>>);

pub fn spawn(
    commands: &mut Commands,
    assets: &AssetServer,
    terrain: &Terrain,
    model: TankModel,
    x: f32,
    z: f32,
    yaw_degrees: f32,
) -> Entity {
    let mut transform = terrain.resting_transform(x, z, yaw_degrees.to_radians(), model.footprint());
    // Las orugas se hunden un poco en la arena.
    transform.translation.y -= 0.03;
    commands
        .spawn((
            model,
            Name::new(model.file()),
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(format!("models/{}.glb", model.file())))),
            transform,
        ))
        .id()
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
