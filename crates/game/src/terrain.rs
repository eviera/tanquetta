//! Terreno: mapa de alturas de 2 × 2 km, malla por parcelas con niveles de detalle y horizonte lejano.

use avian3d::prelude::Collider;
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::VisibilityRange,
    image::ImageLoaderSettings,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
    tasks::ComputeTaskPool,
};

use crate::noise::{fbm, ridged, value};

/// Lado del terreno jugable, en metros.
pub const SIZE: f32 = 2000.0;
/// Separación entre muestras del mapa de alturas.
const STEP: f32 = 1.25;
const SAMPLES: usize = (SIZE / STEP) as usize + 1;
const CHUNKS: usize = 16;
/// Muestras por lado de cada parcela.
const CHUNK_CELLS: usize = (SAMPLES - 1) / CHUNKS;

pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainLayers>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct TerrainLayers {
    #[texture(100)]
    #[sampler(101)]
    sand_color: Handle<Image>,
    #[texture(102)]
    sand_normal: Handle<Image>,
    #[texture(103)]
    gravel_color: Handle<Image>,
    #[texture(104)]
    gravel_normal: Handle<Image>,
    #[texture(105)]
    rock_color: Handle<Image>,
    #[texture(106)]
    rock_normal: Handle<Image>,
}

impl MaterialExtension for TerrainLayers {
    fn fragment_shader() -> ShaderRef {
        "shaders/terrain.wesl".into()
    }
}

/// Alturas precalculadas. Es la única fuente de verdad sobre el suelo.
#[derive(Resource)]
pub struct Terrain {
    heights: Vec<f32>,
}

impl Terrain {
    pub fn generate() -> Self {
        let rows = ComputeTaskPool::get_or_init(Default::default).scope(|scope| {
            for band in (0..SAMPLES).step_by(64) {
                scope.spawn(async move {
                    let mut out = Vec::with_capacity(64 * SAMPLES);
                    for row in band..(band + 64).min(SAMPLES) {
                        for col in 0..SAMPLES {
                            out.push(shape(col as f32 * STEP - SIZE / 2.0, row as f32 * STEP - SIZE / 2.0));
                        }
                    }
                    out
                });
            }
        });
        Self { heights: rows.concat() }
    }

    fn sample(&self, col: usize, row: usize) -> f32 {
        self.heights[row.min(SAMPLES - 1) * SAMPLES + col.min(SAMPLES - 1)]
    }

    /// Altura del suelo en metros, interpolada entre muestras. Fuera del mapa es la del horizonte.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        if x.abs().max(z.abs()) > SIZE / 2.0 {
            return horizon_height(x, z);
        }
        let to_grid = |v: f32| ((v + SIZE / 2.0) / STEP).clamp(0.0, (SAMPLES - 1) as f32 - 0.001);
        let (gx, gz) = (to_grid(x), to_grid(z));
        let (col, row) = (gx as usize, gz as usize);
        let (u, v) = (gx.fract(), gz.fract());
        let near = self.sample(col, row).lerp(self.sample(col + 1, row), u);
        let far = self.sample(col, row + 1).lerp(self.sample(col + 1, row + 1), u);
        near.lerp(far, v)
    }

    /// Altura de la malla que se ve de cerca, que une las muestras con triángulos. Es para lo que va pegado al suelo.
    pub fn surface(&self, x: f32, z: f32) -> f32 {
        let to_grid = |v: f32| ((v + SIZE / 2.0) / STEP).clamp(0.0, (SAMPLES - 1) as f32 - 0.001);
        let (gx, gz) = (to_grid(x), to_grid(z));
        let (col, row, u, v) = (gx as usize, gz as usize, gx.fract(), gz.fract());
        let (right, far) = (self.sample(col + 1, row), self.sample(col, row + 1));
        // La diagonal va de la esquina derecha a la lejana.
        let (corner, u, v) =
            if u + v < 1.0 { (self.sample(col, row), u, v) } else { (self.sample(col + 1, row + 1), 1.0 - v, 1.0 - u) };
        corner + u * (right - corner) + v * (far - corner)
    }

    pub fn normal(&self, x: f32, z: f32, reach: f32) -> Vec3 {
        Vec3::new(
            self.height(x - reach, z) - self.height(x + reach, z),
            2.0 * reach,
            self.height(x, z - reach) - self.height(x, z + reach),
        )
        .normalize()
    }

    /// Apoya un objeto sobre el suelo, inclinado según la pendiente media y girado `yaw`.
    pub fn resting_transform(&self, x: f32, z: f32, yaw: f32, reach: f32) -> Transform {
        let tilt = Quat::from_rotation_arc(Vec3::Y, self.normal(x, z, reach));
        Transform::from_xyz(x, self.height(x, z), z).with_rotation(tilt * Quat::from_rotation_y(yaw))
    }

    /// Superficie sólida, con la misma resolución que la malla que se ve de cerca.
    pub fn collider(&self) -> Collider {
        let rows = (0..SAMPLES).map(|col| (0..SAMPLES).map(|row| self.sample(col, row)).collect()).collect();
        Collider::heightfield(rows, Vec3::new(SIZE, 1.0, SIZE))
    }

    /// Malla de una parcela tomando una de cada `stride` muestras. El borde baja como un faldón para tapar
    /// las grietas entre niveles de detalle distintos.
    fn chunk_mesh(&self, chunk_x: usize, chunk_z: usize, stride: usize) -> Mesh {
        let cells = CHUNK_CELLS / stride;
        let side = cells + 3;
        let skirt = 0.35 * stride as f32;
        let mut positions = Vec::with_capacity(side * side);
        let mut normals = Vec::with_capacity(side * side);
        for j in 0..side {
            for i in 0..side {
                let inner = |k: usize| k.clamp(1, cells + 1) - 1;
                let col = chunk_x * CHUNK_CELLS + inner(i) * stride;
                let row = chunk_z * CHUNK_CELLS + inner(j) * stride;
                let (x, z) = (col as f32 * STEP - SIZE / 2.0, row as f32 * STEP - SIZE / 2.0);
                let border = i == 0 || j == 0 || i == side - 1 || j == side - 1;
                positions.push([x, self.sample(col, row) - if border { skirt } else { 0.0 }, z]);
                // Con un alcance menor al de la malla, el relieve fino aparecería como una trama.
                normals.push(self.normal(x, z, STEP * stride as f32).to_array());
            }
        }
        grid_mesh(positions, normals, side)
    }
}

/// Cima del djebel, aplanada para que entre un tanque: (x, z) y altura, en metros.
pub const SUMMIT: Vec2 = Vec2::new(551.0, -647.0);
const SUMMIT_HEIGHT: f32 = 113.0;

/// Forma del desierto, inspirada en la llanura de Sidi Bou Zid y sus djebels.
fn shape(x: f32, z: f32) -> f32 {
    let warp = |x: f32, z: f32| (x + 60.0 * fbm(x / 210.0, z / 210.0, 2, 900), z + 60.0 * fbm(x / 210.0, z / 210.0, 2, 950));
    let (wx, wz) = warp(x, z);
    let plain = 11.0 * fbm(wx / 480.0, wz / 480.0, 3, 10);
    let hummocks = 1.7 * fbm(wx / 62.0, wz / 62.0, 3, 20);
    // Relieve fino, apenas insinuado: el tanque copia cada ondulación y con más altura cabecea sin parar.
    let bumps = 0.10 * fbm(x / 13.0, z / 13.0, 2, 30);

    // Lechos secos: siguen la línea media de un ruido amplio.
    let line = (value(wx / 430.0 + 3.7, wz / 430.0, 40) - 0.5).abs();
    let wadi = -3.2 * (1.0 - smoothstep(0.004, 0.050, line));

    // Cordillera al norte y un djebel aislado al noreste.
    let north = smoothstep(560.0, 2400.0, -z + 260.0 * fbm(x / 700.0, 0.3, 2, 50));
    let range = north * (30.0 + 360.0 * ridged(wx / 1500.0, wz / 1500.0, 7, 60));
    // Está corrido para que la cima quede a 850 m del punto de partida.
    let (dx, dz) = (x - 43.0, z + 51.0);
    let lone = 1.0 - smoothstep(50.0, 370.0, Vec2::new(dx - 600.0, (dz + 610.0) * 1.3).length());
    let (rx, rz) = warp(dx, dz);
    let djebel = lone * (45.0 + 95.0 * ridged(rx / 330.0, rz / 330.0, 5, 70));
    // Lomas lejanas en el resto del horizonte.
    let away = smoothstep(1300.0, 5200.0, Vec2::new(x, z).length());
    let hills = away * 260.0 * ridged(x / 2900.0, z / 2900.0, 6, 80);

    let mountain = range.max(hills) + djebel;
    let flatness = 1.0 - smoothstep(4.0, 40.0, mountain) * 0.7;
    let ground = plain + (hummocks + wadi) * flatness + bumps + mountain;

    // La cima se inclina un poco hacia el centro del mapa: si fuera horizontal, desde abajo el borde taparía al tanque.
    let from_summit = Vec2::new(x, z) - SUMMIT;
    let level = SUMMIT_HEIGHT + 0.15 * from_summit.dot(SUMMIT.normalize());
    ground.lerp(level, 1.0 - smoothstep(13.0, 34.0, from_summit.length()))
}

pub fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Malla de una grilla cuadrada de `side` × `side` vértices.
fn grid_mesh(positions: Vec<[f32; 3]>, normals: Vec<[f32; 3]>, side: usize) -> Mesh {
    let mut indices = Vec::with_capacity((side - 1) * (side - 1) * 6);
    for row in 0..side as u32 - 1 {
        for col in 0..side as u32 - 1 {
            let a = row * side as u32 + col;
            let (b, c, d) = (a + 1, a + side as u32, a + side as u32 + 1);
            indices.extend([a, c, b, b, c, d]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; positions.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_indices(Indices::U32(indices))
}

/// Separación entre vértices del horizonte, en metros.
const CELL: f32 = 40.0;
/// Hasta dónde son sólidas las montañas que rodean el mapa, medido desde el centro. Más lejos no llega ningún tiro.
const SOLID: f32 = 2400.0;

/// Altura de los triángulos del horizonte, tal como se ven.
fn horizon_height(x: f32, z: f32) -> f32 {
    let (col, row) = ((x / CELL).floor(), (z / CELL).floor());
    let (u, v) = (x / CELL - col, z / CELL - row);
    let corner = |i: f32, j: f32| shape((col + i) * CELL, (row + j) * CELL);
    let (right, below) = (corner(1.0, 0.0), corner(0.0, 1.0));
    if u + v <= 1.0 {
        let a = corner(0.0, 0.0);
        a + (right - a) * u + (below - a) * v
    } else {
        let d = corner(1.0, 1.0);
        d + (below - d) * (1.0 - u) + (right - d) * (1.0 - v)
    }
}

/// Las montañas que rodean el mapa, sólidas y con la misma forma que se ve: frenan los tiros y sostienen tanques.
pub fn horizon_collider() -> Collider {
    let (half, map) = ((SOLID / CELL) as i32, (SIZE / 2.0 / CELL) as i32);
    let side = (half * 2 + 1) as u32;
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for row in -half..=half {
        for col in -half..=half {
            let (x, z) = (col as f32 * CELL, row as f32 * CELL);
            let a = vertices.len() as u32;
            vertices.push(Vec3::new(x, shape(x, z), z));
            let inside = (-map..map).contains(&row) && (-map..map).contains(&col);
            if row < half && col < half && !inside {
                triangles.extend([[a, a + side, a + 1], [a + 1, a + side, a + side + 1]]);
            }
        }
    }
    Collider::trimesh(vertices, triangles)
}

/// Horizonte: grilla gruesa de 20 km que queda por debajo del terreno jugable.
fn horizon_mesh() -> Mesh {
    const SIDE: usize = 501;
    let half = CELL * (SIDE - 1) as f32 / 2.0;
    let (mut positions, mut normals) = (Vec::new(), Vec::new());
    for row in 0..SIDE {
        for col in 0..SIDE {
            let (x, z) = (col as f32 * CELL - half, row as f32 * CELL - half);
            let inside = x.abs().max(z.abs()) < SIZE / 2.0 - 1.0;
            positions.push([x, shape(x, z) - if inside { 40.0 } else { 0.0 }, z]);
            let d = CELL * 0.5;
            let normal = Vec3::new(shape(x - d, z) - shape(x + d, z), 2.0 * d, shape(x, z - d) - shape(x, z + d));
            normals.push(normal.normalize().to_array());
        }
    }
    grid_mesh(positions, normals, SIDE)
}

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<TerrainMaterial>::default())
            .insert_resource(Terrain::generate())
            .add_systems(Startup, spawn_terrain);
    }
}

fn spawn_terrain(
    mut commands: Commands,
    terrain: Res<Terrain>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
) {
    let color = |name: &str| assets.load(format!("textures/terrain/{name}_color.ktx2"));
    let normal = |name: &str| load_linear(&assets, format!("textures/terrain/{name}_normal.ktx2"));
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial { reflectance: 0.25, ..default() },
        extension: TerrainLayers {
            sand_color: color("sand"),
            sand_normal: normal("sand"),
            gravel_color: color("gravel"),
            gravel_normal: normal("gravel"),
            rock_color: color("rock"),
            rock_normal: normal("rock"),
        },
    });

    // (una de cada N muestras, desde, hasta)
    const LEVELS: [(usize, f32, f32); 3] = [(1, 0.0, 230.0), (4, 230.0, 700.0), (10, 700.0, 1.0e6)];
    let terrain = &*terrain;
    let chunks = ComputeTaskPool::get().scope(|scope| {
        for z in 0..CHUNKS {
            for x in 0..CHUNKS {
                scope.spawn(async move { LEVELS.map(|(stride, ..)| terrain.chunk_mesh(x, z, stride)) });
            }
        }
    });
    for (index, levels) in chunks.into_iter().enumerate() {
        // El origen en el centro de la parcela hace que la distancia de los niveles de detalle sea correcta.
        let span = SIZE / CHUNKS as f32;
        let center = Vec3::new(
            (index % CHUNKS) as f32 * span + span / 2.0 - SIZE / 2.0,
            0.0,
            (index / CHUNKS) as f32 * span + span / 2.0 - SIZE / 2.0,
        );
        for (mesh, (_, from, to)) in levels.into_iter().zip(LEVELS) {
            commands.spawn((
                Mesh3d(meshes.add(mesh.translated_by(-center))),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(center),
                VisibilityRange::abrupt(from, to),
                NotShadowCaster,
            ));
        }
    }
    commands.spawn((Name::new("Horizonte"), Mesh3d(meshes.add(horizon_mesh())), MeshMaterial3d(material), NotShadowCaster));
}

/// Carga una textura de datos (normales, rugosidad), que no está en sRGB.
pub fn load_linear(assets: &AssetServer, path: String) -> Handle<Image> {
    assets.load_builder().with_settings(|settings: &mut ImageLoaderSettings| settings.is_srgb = false).load(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_divides_evenly() {
        assert_eq!(CHUNK_CELLS * CHUNKS + 1, SAMPLES);
        assert!([1, 4, 10].iter().all(|stride| CHUNK_CELLS.is_multiple_of(*stride)));
    }

    /// Lo que va pegado al suelo tiene que coincidir con los triángulos que se dibujan.
    #[test]
    fn surface_lies_on_the_triangles() {
        let terrain = Terrain::generate();
        let corner = |i: usize, j: usize| terrain.sample(700 + i, 640 + j);
        let at = |u: f32, v: f32| terrain.surface((700.0 + u) * STEP - SIZE / 2.0, (640.0 + v) * STEP - SIZE / 2.0);
        for (u, v, expected) in [
            (0.0, 0.0, corner(0, 0)),
            (0.5, 0.5, (corner(1, 0) + corner(0, 1)) / 2.0),
            (0.25, 0.25, (2.0 * corner(0, 0) + corner(1, 0) + corner(0, 1)) / 4.0),
            (0.75, 0.75, (2.0 * corner(1, 1) + corner(1, 0) + corner(0, 1)) / 4.0),
            (0.9, 0.5, 0.4 * corner(1, 1) + 0.5 * corner(1, 0) + 0.1 * corner(0, 1)),
        ] {
            assert!((at(u, v) - expected).abs() < 1e-3, "{u} {v}: {} y no {expected}", at(u, v));
        }
    }

    #[test]
    fn height_matches_shape_at_samples() {
        let terrain = Terrain::generate();
        for (x, z) in [(0.0, 0.0), (125.0, -250.0), (-600.0, 437.5)] {
            assert!((terrain.height(x, z) - shape(x, z)).abs() < 0.01);
        }
    }

    #[test]
    fn central_plain_is_drivable() {
        let terrain = Terrain::generate();
        for i in -40..=40 {
            for j in -40..=40 {
                let normal = terrain.normal(i as f32 * 10.0, j as f32 * 10.0, 2.5);
                // Menos de 30° de pendiente.
                assert!(normal.y > 0.866, "pendiente excesiva en {i},{j}: {normal}");
            }
        }
    }
}
