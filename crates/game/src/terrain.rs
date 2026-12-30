//! Terreno: mapa de alturas de 2 × 2 km, malla por parcelas con niveles de detalle y horizonte lejano.

use avian3d::prelude::Collider;
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::VisibilityRange,
    image::{ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
    tasks::ComputeTaskPool,
};

use map::{Climate, Ground, Land, Layout, Map, SAMPLES, SIZE, STEP, Shape, parcel};

use crate::world::{LayOut, Scenery};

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
    /// Distancia a las calles, la plaza y las paredes del pueblo. Sin pueblo queda todo lejos.
    #[texture(107)]
    #[sampler(111)]
    town: Option<Handle<Image>>,
    /// Barro, asfalto y adoquines.
    #[texture(108, dimension = "2d_array")]
    street_color: Option<Handle<Image>>,
    #[texture(109, dimension = "2d_array")]
    street_normal: Option<Handle<Image>>,
    /// Qué hay sembrado en cada lote.
    #[texture(110)]
    fields: Option<Handle<Image>>,
    /// Distancia a las carreteras, y cuánto barro tienen las manzanas verdes.
    #[texture(113)]
    roads: Option<Handle<Image>>,
    #[uniform(112)]
    place: Place,
}

/// Dónde van las dos imágenes que dependen del mapa.
#[derive(ShaderType, Debug, Clone, Copy, Default)]
struct Place {
    /// Esquina y lado de la zona del pueblo, en metros.
    corner: Vec2,
    span: f32,
    /// 1 en el campo verde y 0 en el desierto.
    green: f32,
}

/// Distancia más grande que entra en la imagen del pueblo, en metros. La misma está en `terrain.wesl`.
const REACH: f32 = 6.0;
/// Lado de la imagen de los lotes, y los metros que cubre: bastante más que el mapa, para que las lomas de alrededor también tengan.
const FIELDS: (usize, f32) = (2048, 4000.0);

/// Lo mismo para las carreteras, que siguen por las lomas del horizonte.
const ROADS: (usize, f32) = (2048, 6000.0);
/// Distancia más grande a una carretera que entra en su imagen, en metros. También está en `terrain.wesl`.
const ROADSIDE: f32 = 12.0;

/// Una imagen de datos que no se repite.
fn data_image(side: usize, pixels: Vec<u8>, format: TextureFormat) -> Image {
    let size = Extent3d { width: side as u32, height: side as u32, depth_or_array_layers: 1 };
    let mut image = Image::new(size, TextureDimension::D2, pixels, format, RenderAssetUsages::RENDER_WORLD);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

fn town_image(town: &Layout) -> (Place, Image) {
    let (corner, side, spots) = town.grid();
    let store = |distance: f32| ((distance / REACH * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    let pixels = spots.iter().flat_map(|spot| [spot.mud, spot.paved, spot.square, spot.room].map(store)).collect();
    // Los puntos medidos caen en el centro de cada píxel.
    (Place { corner: corner - 0.5, span: side as f32, green: 0.0 }, data_image(side, pixels, TextureFormat::Rgba8Unorm))
}

/// Trigo, tierra arada, pasto alto y setos, uno por canal.
fn fields_image(seed: u32, town: Option<&Layout>) -> Image {
    let (side, span) = FIELDS;
    let row = |j: usize| {
        (0..side).flat_map(move |i| {
            let at = (Vec2::new(i as f32, j as f32) + 0.5) / side as f32 * span - span / 2.0;
            // Entre las casas no se siembra.
            if town.is_some_and(|town| town.inside(at, 14.0)) {
                return [0; 4];
            }
            let lot = parcel(at, seed);
            let kind = map::chart::kind(lot.crop);
            let sown = |wanted: usize| if kind == wanted { 255 } else { 0 };
            [sown(2), sown(3), sown(1), if lot.hedge { (255.0 * (1.0 - lot.edge / 4.0).clamp(0.0, 1.0)) as u8 } else { 0 }]
        })
    };
    data_image(side, in_bands(side, row), TextureFormat::Rgba8Unorm)
}

/// Calcula las filas de una imagen entre todos los procesadores.
fn in_bands<R: Iterator<Item = u8>>(side: usize, row: impl Fn(usize) -> R + Copy + Send + Sync) -> Vec<u8> {
    let bands = ComputeTaskPool::get().scope(|scope| {
        for band in 0..32 {
            scope.spawn(async move { (side * band / 32..side * (band + 1) / 32).flat_map(row).collect::<Vec<u8>>() });
        }
    });
    bands.concat()
}

fn roads_image(terrain: &Terrain, town: &Layout) -> Image {
    let (side, span) = ROADS;
    let row = |j: usize| {
        (0..side).flat_map(move |i| {
            let at = (Vec2::new(i as f32, j as f32) + 0.5) / side as f32 * span - span / 2.0;
            let edge = terrain.shape().roads().distance(at).unwrap_or(ROADSIDE);
            let green = if town.inside(at, 0.0) { town.green(at).map_or(0.0, |mud| 0.4 + 0.6 * mud) } else { 0.0 };
            [edge / ROADSIDE * 0.5 + 0.5, green].map(|value| (value * 255.0).round().clamp(0.0, 255.0) as u8)
        })
    };
    data_image(side, in_bands(side, row), TextureFormat::Rg8Unorm)
}

impl MaterialExtension for TerrainLayers {
    fn fragment_shader() -> ShaderRef {
        "shaders/terrain.wesl".into()
    }
}

/// El suelo del mapa que se juega, con lo que le hace falta al motor.
#[derive(Resource, Deref)]
pub struct Terrain(Ground);

impl Default for Terrain {
    /// El de la demo.
    fn default() -> Self {
        Self::new(&Map::demo().land)
    }
}

impl Terrain {
    pub fn new(land: &Land) -> Self {
        Self(Ground::new(land))
    }

    /// Si es campo verde, y no desierto.
    pub fn green(&self) -> bool {
        self.shape().land().climate == Climate::Countryside
    }

    /// Altura del suelo en metros. Fuera del mapa es la del horizonte.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        if x.abs().max(z.abs()) > SIZE / 2.0 { horizon_height(self.shape(), x, z) } else { self.0.height(x, z) }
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
fn horizon_height(shape: &Shape, x: f32, z: f32) -> f32 {
    let (col, row) = ((x / CELL).floor(), (z / CELL).floor());
    let (u, v) = (x / CELL - col, z / CELL - row);
    let corner = |i: f32, j: f32| shape.at((col + i) * CELL, (row + j) * CELL);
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
pub fn horizon_collider(shape: &Shape) -> Collider {
    let (half, map) = ((SOLID / CELL) as i32, (SIZE / 2.0 / CELL) as i32);
    let side = (half * 2 + 1) as u32;
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for row in -half..=half {
        for col in -half..=half {
            let (x, z) = (col as f32 * CELL, row as f32 * CELL);
            let a = vertices.len() as u32;
            vertices.push(Vec3::new(x, shape.at(x, z), z));
            let inside = (-map..map).contains(&row) && (-map..map).contains(&col);
            if row < half && col < half && !inside {
                triangles.extend([[a, a + side, a + 1], [a + 1, a + side, a + side + 1]]);
            }
        }
    }
    Collider::trimesh(vertices, triangles)
}

/// Horizonte: grilla gruesa de 20 km que queda por debajo del terreno jugable.
fn horizon_mesh(shape: &Shape) -> Mesh {
    const SIDE: usize = 501;
    let half = CELL * (SIDE - 1) as f32 / 2.0;
    let (mut positions, mut normals) = (Vec::new(), Vec::new());
    for row in 0..SIDE {
        for col in 0..SIDE {
            let (x, z) = (col as f32 * CELL - half, row as f32 * CELL - half);
            let inside = x.abs().max(z.abs()) < SIZE / 2.0 - 1.0;
            positions.push([x, shape.at(x, z) - if inside { 40.0 } else { 0.0 }, z]);
            let d = CELL * 0.5;
            let normal = Vec3::new(shape.at(x - d, z) - shape.at(x + d, z), 2.0 * d, shape.at(x, z - d) - shape.at(x, z + d));
            normals.push(normal.normalize().to_array());
        }
    }
    grid_mesh(positions, normals, SIDE)
}

pub struct TerrainPlugin;

/// Dibuja el suelo. El recurso `Terrain` se arma antes, a partir del mapa.
impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<TerrainMaterial>::default()).add_systems(LayOut, spawn_terrain);
    }
}

fn spawn_terrain(
    mut commands: Commands,
    terrain: Res<Terrain>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let land = terrain.shape().land();
    let green = land.climate == Climate::Countryside;
    let [soft, stony, steep] = if green { ["grass", "meadow", "crag"] } else { ["sand", "gravel", "rock"] };
    let (mut place, town) = terrain.town().map(town_image).unzip();
    place.get_or_insert_default().green = green as i32 as f32;
    let color = |name: &str| assets.load(format!("textures/terrain/{name}_color.ktx2"));
    let normal = |name: &str| load_linear(&assets, format!("textures/terrain/{name}_normal.ktx2"));
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial { reflectance: 0.25, ..default() },
        extension: TerrainLayers {
            sand_color: color(soft),
            sand_normal: normal(soft),
            gravel_color: color(stony),
            gravel_normal: normal(stony),
            rock_color: color(steep),
            rock_normal: normal(steep),
            street_color: town.is_some().then(|| color("street")),
            street_normal: town.is_some().then(|| normal("street")),
            town: town.map(|image| images.add(image)),
            roads: terrain.town().map(|town| images.add(roads_image(&terrain, town))),
            fields: green.then(|| images.add(fields_image(land.seed, terrain.town()))),
            place: place.unwrap_or_default(),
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
                Scenery,
                VisibilityRange::abrupt(from, to),
                NotShadowCaster,
            ));
        }
    }
    commands.spawn((
        Name::new("Horizonte"),
        Scenery,
        Mesh3d(meshes.add(horizon_mesh(terrain.shape()))),
        MeshMaterial3d(material),
        NotShadowCaster,
    ));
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
        let terrain = Terrain::default();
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
        let terrain = Terrain::default();
        for (x, z) in [(0.0, 0.0), (125.0, -250.0), (-600.0, 437.5)] {
            assert!((terrain.height(x, z) - terrain.shape().at(x, z)).abs() < 0.01);
        }
    }

    #[test]
    fn central_plain_is_drivable() {
        let terrain = Terrain::default();
        for i in -40..=40 {
            for j in -40..=40 {
                let normal = terrain.normal(i as f32 * 10.0, j as f32 * 10.0, 2.5);
                // Menos de 30° de pendiente.
                assert!(normal.y > 0.866, "pendiente excesiva en {i},{j}: {normal}");
            }
        }
    }
}
