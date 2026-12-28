//! Humo, polvo, fuego y chispas: cómo se mueven y cómo se dibujan. Quién las crea está en `weapons/effects.rs`, `damage/fate.rs`
//! y `dust.rs`.
//!
//! Cada una es un cuadrado que mira a la cámara. Van todas en una malla que se rehace en cada cuadro y dibuja `puff.wesl`: primero las
//! bocanadas, de atrás hacia adelante, y al final lo que suma luz (chispas y trazadoras).

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    image::ImageSampler,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexFormat},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureDimension, TextureFormat,
    },
    shader::ShaderRef,
};

use map::noise;

use crate::{
    camera::{CameraSet, Orbit},
    sky::{Daylight, LightUp},
};

/// Las que pasan de acá se pierden, empezando por las más viejas.
const MAX_PARTICLES: usize = 6000;
/// Brisa que se lleva el humo y el polvo, en m/s. Es solo para mirar: a los proyectiles los mueve `Weather`. `ESTIMADO`
const BREEZE: Vec3 = Vec3::new(1.15, 0.0, 0.62);
/// Lado de las celdas con las que se calcula cuánto sol le tapa una bocanada a otra, y cuántas se recorren hacia el sol.
const CELL: f32 = 1.8;
const CELLS_TO_SUN: usize = 6;

/// Datos propios de cada vértice: vida gastada, temperatura, sol que recibe y radio. Con temperatura −1 es un pedazo macizo y con
/// −2, un brillo.
const ATTRIBUTE_PUFF: MeshVertexAttribute = MeshVertexAttribute::new("Puff", 0x7A9F_0001, VertexFormat::Float32x4);

pub struct ParticlesPlugin;

/// Después de crearlas, en cada cuadro.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DrawParticles;

impl Plugin for ParticlesPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<PuffMaterial>::default())
            .init_resource::<Particles>()
            .add_systems(Startup, setup)
            .add_systems(PreUpdate, relight.after(LightUp).run_if(resource_changed::<Daylight>))
            .add_systems(Update, (animate, shade, draw).chain().in_set(DrawParticles).after(CameraSet));
    }
}

#[derive(Clone, Copy, Default)]
pub struct Particle {
    pub position: Vec3,
    pub velocity: Vec3,
    pub age: f32,
    pub life: f32,
    /// Radio al nacer y al morir.
    pub size: (f32, f32),
    pub color: Vec3,
    pub alpha: f32,
    /// Cuánto la frena el aire, en 1/s.
    pub drag: f32,
    /// Fracción de la gravedad que la hace caer.
    pub weight: f32,
    /// Si no es cero, se dibuja estirada: cuántos segundos de recorrido abarca.
    pub streak: f32,
    pub spin: f32,
    /// Fuego: 1 es una llama recién encendida. Al enfriarse queda como humo del color de `color`.
    pub heat: f32,
    /// Pedazo macizo, como un cascote o un trozo de chapa.
    pub solid: bool,
    /// Cuánto sol le llega y cuánto la alumbra el fuego cercano. Los calcula `shade`.
    pub light: (f32, f32),
}

impl Particle {
    /// Vida gastada, de 0 a 1.
    fn spent(&self) -> f32 {
        (self.age / self.life).clamp(0.0, 1.0)
    }

    /// Crece rápido al principio y después se expande despacio.
    fn radius(&self) -> f32 {
        self.size.0 + (self.size.1 - self.size.0) * (1.0 - (1.0 - self.spent()).powi(3))
    }

    fn opacity(&self) -> f32 {
        let fade = if self.weight >= 1.0 { 1.0 - self.spent().powi(4) } else { (1.0 - self.spent()).powf(0.8) };
        self.alpha * fade
    }

    /// La flota el aire: la lleva la brisa y la revuelven los remolinos.
    fn drifts(&self) -> bool {
        self.weight < 0.5
    }
}

#[derive(Resource)]
pub struct Particles {
    pub smoke: Vec<Particle>,
    pub glow: Vec<Particle>,
    /// Cuánto humo y polvo se crea, según el nivel gráfico: 1 es lo normal.
    pub density: f32,
}

impl Default for Particles {
    fn default() -> Self {
        Self { smoke: Vec::new(), glow: Vec::new(), density: 1.0 }
    }
}

impl Particles {
    pub fn clear(&mut self) {
        self.smoke.clear();
        self.glow.clear();
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct PuffMaterial {
    /// Cuatro bocanadas: normal, espesor y grano.
    #[texture(0)]
    #[sampler(1)]
    puffs: Handle<Image>,
    /// Ruido que se repite sin costuras, para retorcerlas.
    #[texture(2)]
    #[sampler(3)]
    noise: Handle<Image>,
    /// Luz del sol o de la luna, y del cielo, respecto de una tarde despejada.
    #[uniform(4)]
    light: [Vec4; 2],
}

impl Material for PuffMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/puff.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/puff.wesl".into()
    }

    /// Tapa lo que hay detrás y a la vez puede sumar luz: así el humo y el fuego van en la misma malla, bien ordenados.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// Después de todo lo demás que es transparente, como las marcas de los tiros. Sin esto el orden dependería del centro de la
    /// malla, que abarca el humo de todo el mapa y no dice nada.
    fn depth_bias(&self) -> f32 {
        1.0e5
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_1.at_shader_location(2),
            Mesh::ATTRIBUTE_TANGENT.at_shader_location(3),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(4),
            ATTRIBUTE_PUFF.at_shader_location(5),
        ])?];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Resource)]
struct Canvas(Handle<Mesh>);

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut puffs: ResMut<Assets<PuffMaterial>>,
) {
    let canvas = Canvas(meshes.add(Brush::default().mesh()));
    let puff = PuffMaterial { puffs: images.add(puff_atlas()), noise: images.add(tiling_noise()), light: [Vec4::ONE; 2] };
    let look = (NoFrustumCulling, NotShadowCaster, NotShadowReceiver);
    commands.spawn((Name::new("Partículas"), Mesh3d(canvas.0.clone()), MeshMaterial3d(puffs.add(puff)), look));
    commands.insert_resource(canvas);
}

/// Textura cuadrada de `cells` × `cells` celdas. La función recibe (x, y) corridos en 2 por celda, entre −1 y 1 en la primera.
fn image(side: u32, cells: u32, format: TextureFormat, pixel: impl Fn(f32, f32) -> [f32; 4]) -> Image {
    let whole = side * cells;
    let at = |i: u32| (i as f32 + 0.5) / side as f32 * 2.0 - 1.0;
    let data = (0..whole * whole)
        .flat_map(|i| pixel(at(i % whole), at(i / whole)).map(|value| (value.clamp(0.0, 1.0) * 255.0) as u8))
        .collect();
    let size = Extent3d { width: whole, height: whole, depth_or_array_layers: 1 };
    let mut image = Image::new(size, TextureDimension::D2, data, format, RenderAssetUsages::RENDER_WORLD);
    image.sampler = ImageSampler::linear();
    image
}

/// Cuatro bocanadas distintas, hechas de globos apiñados como un coliflor.
fn puff_atlas() -> Image {
    const LOBES: i32 = 34;
    let lobes: Vec<Vec<Vec4>> = (0..4)
        .map(|puff| {
            let roll = |i: i32, what: u32| noise::hash(i, puff, 70 + what);
            (0..LOBES)
                .map(|i| {
                    // Los de afuera son más chicos y están más atrás.
                    let far = roll(i, 0).sqrt() * 0.66;
                    let (sin, cos) = (roll(i, 1) * std::f32::consts::TAU).sin_cos();
                    let radius = (0.40 - 0.30 * far) * (0.75 + 0.5 * roll(i, 2));
                    Vec4::new(cos * far, sin * far, 0.55 * (1.0 - far * far).sqrt() * roll(i, 3).sqrt(), radius)
                })
                .collect()
        })
        .collect();
    // Altura de la superficie, y qué tan espesa es la nube en ese punto.
    let surface = |puff: usize, x: f32, y: f32| {
        let (dx, dy) =
            (noise::fbm(x * 3.0, y * 3.0, 4, 31 + puff as u32), noise::fbm(x * 3.0 + 9.0, y * 3.0, 4, 57 + puff as u32));
        let (x, y) = (x + 0.13 * dx, y + 0.13 * dy);
        let (mut height, mut bulk) = (0.0_f32, 0.0_f32);
        for lobe in &lobes[puff] {
            let away = ((x - lobe.x).powi(2) + (y - lobe.y).powi(2)) / (lobe.w * lobe.w);
            if away < 1.0 {
                height = height.max(lobe.z + lobe.w * (1.0 - away).sqrt());
                bulk += lobe.w * (1.0 - away) * 0.95;
            }
        }
        (height, bulk)
    };
    image(256, 2, TextureFormat::Rgba8Unorm, |x, y| {
        let cell = |v: f32| if v > 1.0 { (1, v - 2.0) } else { (0, v) };
        let ((column, x), (row, y)) = (cell(x), cell(y));
        let puff = row * 2 + column;
        let step = 0.016;
        let bulk = surface(puff, x, y).1;
        let slope = |dx: f32, dy: f32| (surface(puff, x + dx, y + dy).0 - surface(puff, x - dx, y - dy).0) / (2.0 * step);
        // La v de la textura crece hacia abajo.
        let detail = Vec3::new(-slope(step, 0.0), slope(0.0, step), 1.6).normalize();
        let round = Vec3::new(x, -y, (1.2 - x * x - y * y).max(0.05).sqrt()).normalize();
        let normal = (detail * 0.55 + round).normalize() * 0.5 + 0.5;
        let grain = 0.5 + 0.5 * noise::fbm(x * 6.0, y * 6.0, 4, 91 + puff as u32);
        let edge = ((1.0 - (x * x + y * y).sqrt()) * 3.0).clamp(0.0, 1.0);
        [normal.x, normal.y, bulk * edge, grain]
    })
}

/// Dos ruidos independientes que se repiten sin costuras.
fn tiling_noise() -> Image {
    let wave = |x: f32, y: f32, seed: u32| {
        let (mut sum, mut amplitude) = (0.0, 0.5);
        for octave in 0..4 {
            let period = 4 << octave;
            let (u, v) = (x * period as f32, y * period as f32);
            let (iu, iv) = (u.floor(), v.floor());
            let ease = |t: f32| t * t * (3.0 - 2.0 * t);
            let (fu, fv) = (ease(u - iu), ease(v - iv));
            let at = |du: i32, dv: i32| {
                noise::hash((iu as i32 + du).rem_euclid(period), (iv as i32 + dv).rem_euclid(period), seed + octave as u32)
            };
            let (top, bottom) = (at(0, 0).lerp(at(1, 0), fu), at(0, 1).lerp(at(1, 1), fu));
            sum += amplitude * top.lerp(bottom, fv);
            amplitude *= 0.5;
        }
        sum / 0.9375
    };
    let mut image = image(128, 1, TextureFormat::Rgba8Unorm, |x, y| {
        let (x, y) = (x * 0.5 + 0.5, y * 0.5 + 0.5);
        [wave(x, y, 11), wave(x, y, 29), 0.0, 1.0]
    });
    // El muestreo por defecto del juego repite la textura.
    image.sampler = ImageSampler::Default;
    image
}

fn animate(time: Res<Time>, mut particles: ResMut<Particles>) {
    let dt = time.delta_secs();
    // Los remolinos cambian despacio.
    let clock = time.elapsed_secs() % 3600.0 * 0.35;
    let particles = &mut *particles;
    for list in [&mut particles.smoke, &mut particles.glow] {
        let excess = list.len().saturating_sub(MAX_PARTICLES);
        list.drain(..excess);
        for particle in list.iter_mut() {
            particle.age += dt;
            let mut wind = Vec3::ZERO;
            if particle.drifts() && particle.drag > 0.0 {
                // Cerca del suelo sopla menos: a medida que sube, la lleva más.
                wind = BREEZE * (0.35 + 0.22 * particle.age).min(1.8);
                if particle.life > 1.5 {
                    let p = particle.position * 0.42;
                    let eddy = |a: f32, b: f32, seed: u32| noise::value(a, b, seed) - 0.5;
                    let push = Vec3::new(
                        eddy(p.z + 7.0, p.y - clock, 3),
                        0.6 * eddy(p.x, p.z + clock, 5),
                        eddy(p.x + 31.0, p.y - clock, 7),
                    );
                    particle.velocity += push * 4.2 * dt;
                }
            }
            particle.velocity = wind + (particle.velocity - wind) * (-particle.drag * dt).exp();
            particle.velocity.y -= 9.8 * particle.weight * dt;
            particle.position += particle.velocity * dt;
        }
        // Un destello dura al menos el cuadro en que nace, aunque el juego vaya lento.
        list.retain(|particle| particle.age - dt < particle.life);
    }
}

/// El humo se oscurece con el cielo.
fn relight(daylight: Res<Daylight>, puffs: Query<&MeshMaterial3d<PuffMaterial>>, mut materials: ResMut<Assets<PuffMaterial>>) {
    let usual = Daylight::default();
    let light = [daylight.beam * daylight.direct / usual.beam, daylight.ambient / usual.ambient].map(|part| part.extend(0.0));
    for puff in &puffs {
        if let Some(mut material) = materials.get_mut(&puff.0) {
            material.light = light;
        }
    }
}

fn cell(position: Vec3) -> IVec3 {
    (position / CELL).floor().as_ivec3()
}

/// Cuánto sol le llega a cada bocanada a través de las demás, y cuánto la alumbra el fuego que tiene cerca.
fn shade(
    time: Res<Time>,
    mut particles: ResMut<Particles>,
    daylight: Res<Daylight>,
    mut grid: Local<HashMap<IVec3, (f32, f32)>>,
) {
    grid.clear();
    for particle in particles.smoke.iter().filter(|particle| !particle.solid) {
        let size = particle.radius();
        let bulk = (size * size / (CELL * CELL)).min(2.5);
        let heat = particle.heat * (1.0 - 1.3 * particle.spent()).max(0.0);
        let filled = grid.entry(cell(particle.position)).or_default();
        // Las llamas dejan pasar la luz.
        filled.0 += particle.opacity() * bulk * (1.0 - heat).max(0.0);
        filled.1 += heat * particle.opacity() * bulk;
    }
    let step = daylight.key * CELL;
    let ease = 1.0 - (-time.delta_secs() * 7.0).exp();
    for particle in particles.smoke.iter_mut().filter(|particle| !particle.solid) {
        let mut thickness = 0.0;
        for i in 1..=CELLS_TO_SUN {
            thickness += grid.get(&cell(particle.position + step * i as f32)).map_or(0.0, |filled| filled.0);
        }
        // El fuego alumbra sobre todo lo que tiene encima.
        let warmth: f32 = [0.0, -1.0, -2.0]
            .map(|below| {
                grid.get(&cell(particle.position + Vec3::Y * below * CELL)).map_or(0.0, |filled| filled.1 / (1.0 - below))
            })
            .iter()
            .sum();
        let target = ((-0.42 * thickness).exp(), warmth.min(3.0));
        // Pasa de una celda a otra de a poco, para que no titile.
        let ease = if particle.light == (0.0, 0.0) { 1.0 } else { ease };
        particle.light.0 += (target.0 - particle.light.0) * ease;
        particle.light.1 += (target.1 - particle.light.1) * ease;
    }
}

/// Acumula cuadrados y arma con ellos una malla.
#[derive(Default)]
pub struct Brush {
    positions: Vec<Vec3>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    /// Solo para las bocanadas; lo que se agrega sin estos datos es un brillo.
    tangents: Vec<[f32; 4]>,
    extras: Vec<[f32; 2]>,
    puffs: Vec<[f32; 4]>,
}

impl Brush {
    /// Cuadrado de esquinas `center ± a ± b`.
    pub fn quad(&mut self, center: Vec3, a: Vec3, b: Vec3, color: Vec3, alpha: f32) {
        self.positions.extend([center - a - b, center + a - b, center + a + b, center - a + b]);
        self.uvs.extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        self.colors.extend([[color.x, color.y, color.z, alpha]; 4]);
    }

    /// Tramo de cinta entre dos puntos, con su ancho y su opacidad en cada extremo.
    pub fn ribbon(&mut self, ends: [(Vec3, f32, f32); 2], eye: Vec3, color: Vec3) {
        let [(from, _, _), (to, _, _)] = ends;
        let side = (to - from).cross(eye - to).normalize_or_zero();
        for (point, width, alpha) in ends {
            self.positions.extend([point - side * width, point + side * width]);
            self.uvs.extend([[0.0, 0.5], [1.0, 0.5]]);
            self.colors.extend([[color.x, color.y, color.z, alpha]; 2]);
        }
        // Mismo orden de vértices que un cuadrado.
        let n = self.positions.len();
        self.positions.swap(n - 1, n - 2);
        self.uvs.swap(n - 1, n - 2);
    }

    /// Los dos semiejes del cuadrado de una partícula.
    fn axes(particle: &Particle, view: &Transform) -> (Vec3, Vec3, Vec3) {
        let size = particle.radius();
        if particle.streak > 0.0 {
            let axis = particle.velocity * particle.streak / 2.0;
            let side = axis.cross(view.translation - particle.position).normalize_or_zero() * size;
            (particle.position - axis, side, axis + axis.normalize_or_zero() * size)
        } else {
            let turn = view.rotation * Quat::from_rotation_z(particle.spin);
            (particle.position, turn * Vec3::X * size, turn * Vec3::Y * size)
        }
    }

    /// Agrega los brillos de otro, que quedan por encima.
    fn append(&mut self, glow: Self) {
        self.positions.extend(glow.positions);
        self.uvs.extend(glow.uvs);
        self.colors.extend(glow.colors);
    }

    fn glow(&mut self, particle: &Particle, view: &Transform) {
        let (center, a, b) = Self::axes(particle, view);
        self.quad(center, a, b, particle.color, particle.opacity());
    }

    fn puff(&mut self, particle: &Particle, view: &Transform) {
        let (center, a, b) = Self::axes(particle, view);
        self.quad(center, a, b, particle.color, particle.opacity());
        let right = a.normalize_or(Vec3::X);
        // El giro es propio de cada una: sirve también para elegir su dibujo.
        let seed = (particle.spin * 57.3).rem_euclid(97.0);
        let heat = if particle.solid { -1.0 } else { particle.heat * (1.0 - 1.15 * particle.spent()).max(0.0) };
        self.tangents.extend([[right.x, right.y, right.z, 1.0]; 4]);
        self.extras.extend([[seed, particle.light.1]; 4]);
        self.puffs.extend([[particle.spent(), heat, particle.light.0, particle.radius()]; 4]);
    }

    pub fn mesh(mut self) -> Mesh {
        if self.positions.is_empty() {
            // Una malla vacía no se puede subir a la placa de video.
            self.quad(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.0);
        }
        let count = self.positions.len();
        self.tangents.resize(count, [1.0, 0.0, 0.0, 1.0]);
        self.extras.resize(count, [0.0; 2]);
        self.puffs.resize(count, [0.0, -2.0, 0.0, 0.0]);
        let indices = (0..count as u32).step_by(4).flat_map(|i| [i, i + 1, i + 2, i, i + 2, i + 3]).collect();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![Vec3::Y; count])
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.extras)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tangents)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
            .with_inserted_attribute(ATTRIBUTE_PUFF, self.puffs)
            .with_inserted_indices(Indices::U32(indices))
    }
}

/// Brillos que agregan otros sistemas: las trazadoras.
#[derive(Resource, Default)]
pub struct Streaks(pub Brush);

fn draw(
    mut particles: ResMut<Particles>,
    mut streaks: ResMut<Streaks>,
    camera: Single<&Transform, With<Orbit>>,
    canvas: Res<Canvas>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let view = *camera;
    let ahead = view.forward();
    let depth = |particle: &Particle| (particle.position - view.translation).dot(*ahead);
    // El humo se pinta de atrás hacia adelante.
    particles.smoke.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
    let mut smoke = Brush::default();
    // Lo que quedó detrás de la cámara no se dibuja.
    let seen = particles.smoke.iter().filter(|particle| depth(particle) > -particle.radius());
    seen.for_each(|particle| smoke.puff(particle, view));
    smoke.append(std::mem::take(&mut streaks.0));
    particles.glow.iter().for_each(|particle| smoke.glow(particle, view));
    // Si el asset no está, no hay nada que dibujar.
    let _ = meshes.insert(&canvas.0, smoke.mesh());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dentro de una columna, el lado que da al sol queda más claro que el otro, y el humo que está sobre las llamas se alumbra.
    #[test]
    fn a_cloud_shades_itself_and_fire_lights_it() {
        let puff = |x: f32, y: f32, heat: f32| Particle {
            position: Vec3::new(x, y, 0.0),
            life: 10.0,
            size: (2.0, 2.0),
            alpha: 0.8,
            heat,
            ..default()
        };
        let mut particles = Particles::default();
        particles.smoke.extend((0..8).map(|i| puff(i as f32, 20.0, 0.0)));
        particles.smoke.extend([puff(100.0, 0.0, 1.0), puff(100.0, 2.0, 0.0)]);
        let mut app = App::new();
        app.insert_resource(particles).init_resource::<Time>().add_systems(Update, shade);
        // El sol viene del este.
        let mut daylight = Daylight::default();
        daylight.key = Vec3::X;
        app.insert_resource(daylight);
        app.update();
        let smoke = &app.world().resource::<Particles>().smoke;
        let sunny: Vec<f32> = smoke[..8].iter().map(|particle| particle.light.0).collect();
        assert!(sunny.is_sorted() && sunny[7] > 0.95 && sunny[0] < 0.5, "{sunny:?}");
        assert!(smoke[9].light.1 > 0.2 && smoke[0].light.1 == 0.0);
    }

    #[test]
    fn smoke_rises_and_drifts_with_the_breeze_and_debris_falls() {
        let mut app = App::new();
        let smoke = Particle { life: 20.0, drag: 0.55, weight: -0.11, velocity: Vec3::Y * 3.0, ..default() };
        let debris = Particle { life: 20.0, weight: 1.0, solid: true, ..default() };
        app.insert_resource(Particles { smoke: vec![smoke, debris], ..default() });
        app.init_resource::<Time>().add_systems(Update, animate);
        for _ in 0..300 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_millis(16));
            app.update();
        }
        let smoke = &app.world().resource::<Particles>().smoke;
        assert!(smoke[0].position.y > 6.0 && smoke[0].position.dot(BREEZE.normalize()) > 2.0, "{:?}", smoke[0].position);
        assert!(smoke[1].position.y < -80.0 && smoke[1].position.xz().length() < 1e-3);
    }
}
