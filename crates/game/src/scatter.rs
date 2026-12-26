//! Rocas, piedras y arbustos repartidos por el terreno.

use bevy::{
    camera::visibility::VisibilityRange,
    gltf::{Gltf, GltfMesh},
    light::NotShadowCaster,
    prelude::*,
    render::render_resource::Face,
};

use crate::{
    noise::{fbm, hash},
    terrain::{SIZE, Terrain, load_linear},
};

struct Kind {
    /// Prefijo de las piezas en `scatter.glb` y nombre de sus texturas.
    name: &'static str,
    variants: usize,
    /// Lado de la celda en la que puede aparecer uno, en metros.
    cell: f32,
    /// Probabilidad máxima por celda.
    density: f32,
    scale: (f32, f32),
    view_distance: f32,
    casts_shadow: bool,
}

const KINDS: [Kind; 5] = [
    Kind {
        name: "boulder_a",
        variants: 1,
        cell: 38.0,
        density: 0.20,
        scale: (0.5, 1.5),
        view_distance: 1200.0,
        casts_shadow: true,
    },
    Kind {
        name: "boulder_b",
        variants: 1,
        cell: 21.0,
        density: 0.22,
        scale: (0.6, 2.2),
        view_distance: 700.0,
        casts_shadow: true,
    },
    Kind { name: "rock", variants: 2, cell: 9.0, density: 0.28, scale: (0.5, 1.7), view_distance: 260.0, casts_shadow: true },
    Kind { name: "stone", variants: 5, cell: 3.2, density: 0.34, scale: (0.8, 2.2), view_distance: 70.0, casts_shadow: false },
    Kind { name: "shrub", variants: 4, cell: 5.5, density: 0.50, scale: (0.30, 0.80), view_distance: 170.0, casts_shadow: true },
];

/// Zonas sin objetos: (centro, radio). Ahí se colocan los tanques.
#[derive(Resource, Default)]
pub struct Clearings(pub Vec<(Vec2, f32)>);

#[derive(Resource)]
struct ScatterAsset(Handle<Gltf>);

pub struct ScatterPlugin;

impl Plugin for ScatterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Clearings>()
            .add_systems(Startup, |mut commands: Commands, assets: Res<AssetServer>| {
                commands.insert_resource(ScatterAsset(assets.load("models/scatter.glb")));
            })
            .add_systems(Update, spawn_scatter.run_if(resource_exists::<ScatterAsset>));
    }
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn spawn_scatter(
    mut commands: Commands,
    asset: Res<ScatterAsset>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    terrain: Res<Terrain>,
    clearings: Res<Clearings>,
    assets: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(gltf) = gltfs.get(&asset.0) else { return };
    for (index, kind) in KINDS.iter().enumerate() {
        let seed = 7000 + 100 * index as u32;
        let foliage = kind.name == "shrub";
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
                let mesh = gltf.named_meshes.get(format!("{}_{i}", kind.name).as_str())?;
                Some(gltf_meshes.get(mesh)?.primitives[0].mesh.clone())
            })
            .collect();
        if variants.is_empty() {
            warn!("faltan piezas de {} en scatter.glb", kind.name);
            continue;
        }
        // Una sola distancia por tipo: la GPU admite una cantidad limitada de rangos distintos.
        let far = kind.view_distance;
        let range = VisibilityRange { start_margin: 0.0..0.0, end_margin: far * 0.85..far, use_aabb: false };
        let cells = (SIZE / kind.cell) as i32;
        let mut batch = Vec::new();
        for i in 0..cells {
            for j in 0..cells {
                let random = |salt| hash(i, j, seed + salt);
                let x = (i as f32 + random(0)) * kind.cell - SIZE / 2.0;
                let z = (j as f32 + random(1)) * kind.cell - SIZE / 2.0;
                // Se agrupan en manchones en vez de repartirse parejo.
                let clump = (fbm(x / 75.0, z / 75.0, 3, 300 + index as u32) * 1.9 + 0.5).clamp(0.05, 1.0);
                if random(2) > kind.density * clump || clearings.0.iter().any(|(c, r)| c.distance(Vec2::new(x, z)) < *r) {
                    continue;
                }
                let size = kind.scale.0 + (kind.scale.1 - kind.scale.0) * random(3).powi(2);
                let mut transform = terrain.resting_transform(x, z, random(4) * std::f32::consts::TAU, 0.6);
                if foliage {
                    transform.rotation = Quat::from_rotation_y(random(4) * std::f32::consts::TAU);
                }
                // Semienterradas en la arena.
                transform.translation.y -= size * if foliage { 0.05 } else { 0.03 + 0.12 * random(5) };
                transform.scale = Vec3::splat(size);
                let mesh = variants[(random(6) * variants.len() as f32) as usize % variants.len()].clone();
                batch.push((Mesh3d(mesh), MeshMaterial3d(material.clone()), transform, range.clone()));
            }
        }
        info!("{}: {} instancias", kind.name, batch.len());
        if kind.casts_shadow {
            commands.spawn_batch(batch);
        } else {
            commands.spawn_batch(batch.into_iter().map(|bundle| (bundle, NotShadowCaster)));
        }
    }
    commands.remove_resource::<ScatterAsset>();
}
