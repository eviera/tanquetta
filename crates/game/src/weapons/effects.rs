//! Lo que se ve al disparar: trazadoras, fogonazos, tierra levantada, chispas y marcas en el acero.
//!
//! Todas las partículas se dibujan en dos mallas que se rearman en cada cuadro: una opaca (humo y tierra) y otra que
//! suma luz (fuego, chispas y trazadoras).

use std::collections::VecDeque;

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use super::{Dice, Fired, Impact, Projectile, Surface};
use crate::{camera, noise};

const MAX_PARTICLES: usize = 3000;
const MAX_MARKS: usize = 250;
/// Grosor aparente mínimo de una trazadora, como fracción de la distancia, para que se vea de lejos.
const MIN_GLOW: f32 = 0.0011;

// Colores en luz lineal. Los que pasan de 1 encandilan.
const SAND: Vec3 = Vec3::new(1.05, 0.65, 0.30);
const CLOD: Vec3 = Vec3::new(0.20, 0.14, 0.09);
const STONE: Vec3 = Vec3::new(0.90, 0.68, 0.46);
const SMOKE: Vec3 = Vec3::new(0.88, 0.66, 0.45);
const SOOT: Vec3 = Vec3::new(0.13, 0.105, 0.085);
const FLAME: Vec3 = Vec3::new(9.0, 4.2, 1.2);
const SPARK: Vec3 = Vec3::new(14.0, 7.5, 2.6);
const TRACER: Vec3 = Vec3::new(14.0, 5.0, 0.9);

const WAKE: Vec3 = Vec3::new(3.0, 2.6, 2.1);

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Particles>()
            .init_resource::<Marks>()
            .add_systems(Startup, setup)
            .add_systems(Update, (emit, mark_steel, animate, draw).chain().after(camera::follow));
    }
}

#[derive(Clone, Copy, Default)]
struct Particle {
    position: Vec3,
    velocity: Vec3,
    age: f32,
    life: f32,
    /// Radio al nacer y al morir.
    size: (f32, f32),
    color: Vec3,
    alpha: f32,
    /// Cuánto la frena el aire, en 1/s.
    drag: f32,
    /// Fracción de la gravedad que la hace caer.
    weight: f32,
    /// Si no es cero, se dibuja estirada: cuántos segundos de recorrido abarca.
    streak: f32,
    spin: f32,
}

#[derive(Resource, Default)]
struct Particles {
    smoke: Vec<Particle>,
    glow: Vec<Particle>,
}

#[derive(Resource)]
struct Canvas {
    smoke: Handle<Mesh>,
    glow: Handle<Mesh>,
}

/// Marca que deja un impacto en el acero.
#[derive(Component)]
pub struct Mark;

#[derive(Resource, Default)]
struct Marks {
    placed: VecDeque<Entity>,
    look: Option<(Handle<Mesh>, Handle<StandardMaterial>)>,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut marks: ResMut<Marks>,
) {
    let mut layer = |texture: Image, alpha_mode: AlphaMode| {
        let mesh = meshes.add(Brush::default().mesh());
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color_texture: Some(images.add(texture)),
                unlit: true,
                alpha_mode,
                double_sided: true,
                cull_mode: None,
                fog_enabled: false,
                ..default()
            })),
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
        ));
        mesh
    };
    // Bocanada: borde irregular, y más clara arriba, donde le da el sol.
    let puff = texture(128, |x, y| {
        let lumps = noise::fbm(x * 2.3 + 7.0, y * 2.3, 4, 11);
        let body = 1.0 - (x * x + y * y).sqrt() * 1.12 + lumps * 0.55;
        let shade = 0.86 - 0.16 * y + 0.35 * noise::fbm(x * 3.0, y * 3.0 + 5.0, 3, 23);
        (shade.clamp(0.4, 1.0), (body * 1.7).clamp(0.0, 1.0).powf(1.4) * edge(x, y))
    });
    let halo = texture(64, |x, y| (1.0, (1.0 - (x * x + y * y).sqrt()).max(0.0).powf(2.2)));
    let canvas = Canvas { smoke: layer(puff, AlphaMode::Blend), glow: layer(halo, AlphaMode::Add) };
    commands.insert_resource(canvas);

    // Metal pelado en el centro y pintura quemada alrededor.
    let scar = texture(64, |x, y| {
        let radius = (x * x + y * y).sqrt() + 0.18 * noise::fbm(x * 4.0, y * 4.0, 3, 5);
        let bare = 1.0 - (radius / 0.28).clamp(0.0, 1.0).powi(4);
        (0.06 + 0.20 * bare, ((1.0 - radius) * 1.5).clamp(0.0, 0.92))
    });
    marks.look = Some((
        meshes.add(Rectangle::new(2.0, 2.0)),
        materials.add(StandardMaterial {
            base_color_texture: Some(images.add(scar)),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.55,
            metallic: 0.5,
            depth_bias: 50.0,
            ..default()
        }),
    ));
}

/// Desvanece las esquinas de una textura redonda.
fn edge(x: f32, y: f32) -> f32 {
    ((1.0 - (x * x + y * y).sqrt()) * 5.0).clamp(0.0, 1.0)
}

/// Textura cuadrada a partir de una función (x, y) entre −1 y 1 que da brillo y opacidad.
fn texture(side: u32, pixel: impl Fn(f32, f32) -> (f32, f32)) -> Image {
    let at = |i: u32| (i as f32 + 0.5) / side as f32 * 2.0 - 1.0;
    let data = (0..side * side)
        .flat_map(|i| {
            let (shade, alpha) = pixel(at(i % side), at(i / side));
            let shade = (shade.clamp(0.0, 1.0) * 255.0) as u8;
            [shade, shade, shade, (alpha.clamp(0.0, 1.0) * 255.0) as u8]
        })
        .collect();
    let size = Extent3d { width: side, height: side, depth_or_array_layers: 1 };
    Image::new(size, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD)
}

/// Convierte tiros e impactos en partículas.
fn emit(
    mut fired: MessageReader<Fired>,
    mut impacts: MessageReader<Impact>,
    mut particles: ResMut<Particles>,
    mut dice: ResMut<Dice>,
) {
    let dice = &mut *dice;
    for shot in fired.read() {
        muzzle_blast(&mut particles, dice, shot);
    }
    for impact in impacts.read() {
        let up = (impact.normal + Vec3::Y * 0.6).normalize();
        // Tamaño relativo a un perforante de 2 cm a media distancia.
        let scale = ((impact.energy + impact.explosive * 4600.0) / 20_000.0).powf(0.33);
        match impact.surface {
            Surface::Sand => dust(&mut particles, dice, impact, up, SAND, scale),
            Surface::Rock => {
                dust(&mut particles, dice, impact, up, STONE, scale * 0.8);
                sparks(&mut particles, dice, impact, 5, scale);
            }
            Surface::Steel => {
                sparks(&mut particles, dice, impact, (10.0 + 22.0 * scale) as usize, scale);
                particles.glow.push(flash(impact.point + impact.normal * 0.05, 0.34 * scale, 0.05, SPARK));
                puffs(&mut particles, dice, impact.point, impact.normal * 1.5, 3, SMOKE, 0.4 * scale, 0.35);
            }
            Surface::Air => {}
        }
        if impact.explosive > 0.0 {
            particles.glow.push(flash(impact.point + impact.normal * 0.15, 1.1, 0.07, FLAME));
            puffs(&mut particles, dice, impact.point, impact.normal * 2.0, 9, SOOT, 1.0, 0.6);
            sparks(&mut particles, dice, impact, 16, 1.0);
        }
    }
    let excess = particles.smoke.len().saturating_sub(MAX_PARTICLES);
    particles.smoke.drain(..excess);
    let excess = particles.glow.len().saturating_sub(MAX_PARTICLES);
    particles.glow.drain(..excess);
}

fn flash(position: Vec3, radius: f32, life: f32, color: Vec3) -> Particle {
    Particle { position, life, size: (radius, radius * 0.6), color, alpha: 1.0, ..default() }
}

fn muzzle_blast(particles: &mut Particles, dice: &mut Dice, shot: &Fired) {
    let big = shot.caliber > 0.015;
    let scale = if big { 1.0 } else { 0.4 };
    for i in 0..3 {
        let reach = (0.10 + 0.22 * i as f32) * scale;
        let radius = (0.30 - 0.07 * i as f32) * scale * dice.range(0.8, 1.25);
        let mut fire = flash(shot.muzzle + shot.direction * reach, radius, 0.035, FLAME);
        fire.velocity = shot.carrier;
        particles.glow.push(fire);
    }
    let (count, alpha) = if big { (5, 0.30) } else { (1, 0.16) };
    for _ in 0..count {
        particles.smoke.push(Particle {
            position: shot.muzzle + shot.direction * dice.range(0.1, 0.5) * scale,
            velocity: shot.carrier + shot.direction * dice.range(3.0, 11.0) * scale + dice.ball() * 1.2 * scale,
            life: dice.range(0.7, 1.5),
            size: (0.10 * scale, dice.range(0.45, 0.8) * scale),
            color: SMOKE * 1.3,
            alpha,
            drag: 4.5,
            weight: -0.01,
            spin: dice.range(-0.7, 0.7),
            ..default()
        });
    }
}

#[expect(clippy::too_many_arguments, reason = "parámetros de una nube")]
fn puffs(
    particles: &mut Particles,
    dice: &mut Dice,
    point: Vec3,
    push: Vec3,
    count: usize,
    color: Vec3,
    radius: f32,
    alpha: f32,
) {
    for _ in 0..count {
        particles.smoke.push(Particle {
            position: point + dice.ball() * 0.15 * radius,
            velocity: push * dice.range(0.3, 1.2) + dice.ball() * push.length(),
            life: dice.range(0.8, 2.2),
            size: (0.18 * radius, dice.range(0.6, 1.1) * radius),
            color: color * dice.range(0.85, 1.15),
            alpha,
            drag: 3.0,
            weight: -0.02,
            spin: dice.range(-0.7, 0.7),
            ..default()
        });
    }
}

/// Columna de tierra, con cascotes que caen.
fn dust(particles: &mut Particles, dice: &mut Dice, impact: &Impact, up: Vec3, color: Vec3, scale: f32) {
    let forward = impact.velocity.reject_from_normalized(impact.normal).normalize_or_zero();
    for i in 0..12 {
        let lift = i as f32 / 11.0;
        particles.smoke.push(Particle {
            position: impact.point + up * 0.06 * scale + dice.ball() * 0.08 * scale,
            velocity: (up * (1.0 + 7.5 * lift) + forward * dice.range(0.0, 2.0) + dice.ball() * 1.3) * scale,
            life: dice.range(1.0, 1.9) + 0.9 * scale * (1.0 - lift),
            size: (0.10 * scale, dice.range(0.45, 0.95) * scale),
            color: color * dice.range(0.85, 1.1),
            alpha: 0.62,
            drag: 2.8,
            weight: 0.05,
            spin: dice.range(-0.7, 0.7),
            ..default()
        });
    }
    for _ in 0..(14.0 * scale) as usize {
        particles.smoke.push(Particle {
            position: impact.point + up * 0.05,
            velocity: (up * dice.range(2.0, 7.5) + forward * dice.range(-0.5, 2.0) + dice.ball() * 2.4) * scale.sqrt(),
            life: dice.range(0.5, 1.1),
            size: (dice.range(0.015, 0.045) * scale, 0.01),
            color: if color == SAND { CLOD } else { color * 0.6 },
            alpha: 1.0,
            drag: 0.4,
            weight: 1.0,
            streak: 0.012,
            ..default()
        });
    }
}

fn sparks(particles: &mut Particles, dice: &mut Dice, impact: &Impact, count: usize, scale: f32) {
    let slide = impact.velocity.reject_from_normalized(impact.normal) / impact.velocity.length().max(1.0);
    for _ in 0..count {
        let direction = (impact.normal * dice.range(0.1, 1.0) + slide * 1.2 + dice.ball() * 0.9).normalize_or(impact.normal);
        particles.glow.push(Particle {
            position: impact.point + impact.normal * 0.02,
            velocity: direction * dice.range(6.0, 38.0) * scale.sqrt(),
            life: dice.range(0.10, 0.45),
            size: (0.016 * scale.sqrt(), 0.005),
            color: SPARK,
            alpha: 1.0,
            drag: 3.0,
            weight: 1.0,
            streak: 0.022,
            ..default()
        });
    }
}

/// Pega una marca en la pieza golpeada, así se mueve con ella.
fn mark_steel(
    mut commands: Commands,
    mut impacts: MessageReader<Impact>,
    mut marks: ResMut<Marks>,
    parts: Query<&GlobalTransform>,
) {
    for impact in impacts.read() {
        let (Some(part), Some((mesh, material))) = (impact.part, marks.look.clone()) else { continue };
        let Ok(place) = parts.get(part) else { continue };
        let turn = Quat::from_rotation_arc(Vec3::Z, impact.normal) * Quat::from_rotation_z(impact.point.x * 97.0);
        let radius = impact.caliber * 3.8;
        let world =
            Transform::from_translation(impact.point + impact.normal * 0.006).with_rotation(turn).with_scale(Vec3::splat(radius));
        let local = GlobalTransform::from(world).reparented_to(place);
        let mark = commands.spawn((Mark, Mesh3d(mesh), MeshMaterial3d(material), NotShadowCaster, local, ChildOf(part))).id();
        marks.placed.push_back(mark);
        if marks.placed.len() > MAX_MARKS
            && let Some(oldest) = marks.placed.pop_front()
        {
            commands.entity(oldest).try_despawn();
        }
    }
}

fn animate(time: Res<Time>, mut particles: ResMut<Particles>) {
    let dt = time.delta_secs();
    let particles = &mut *particles;
    for list in [&mut particles.smoke, &mut particles.glow] {
        for particle in list.iter_mut() {
            particle.age += dt;
            particle.velocity *= (-particle.drag * dt).exp();
            particle.velocity.y -= 9.8 * particle.weight * dt;
            particle.position += particle.velocity * dt;
        }
        // Un destello dura al menos el cuadro en que nace, aunque el juego vaya lento.
        list.retain(|particle| particle.age - dt < particle.life);
    }
}

/// Acumula cuadrados y arma con ellos una malla.
#[derive(Default)]
struct Brush {
    positions: Vec<Vec3>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
}

impl Brush {
    /// Cuadrado de esquinas `center ± a ± b`.
    fn quad(&mut self, center: Vec3, a: Vec3, b: Vec3, color: Vec3, alpha: f32) {
        self.positions.extend([center - a - b, center + a - b, center + a + b, center - a + b]);
        self.uvs.extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        self.colors.extend([[color.x, color.y, color.z, alpha]; 4]);
    }

    /// Tramo de cinta entre dos puntos, con su ancho y su opacidad en cada extremo.
    fn ribbon(&mut self, ends: [(Vec3, f32, f32); 2], eye: Vec3, color: Vec3) {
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

    fn particle(&mut self, particle: &Particle, view: &Transform) {
        let life = (particle.age / particle.life).clamp(0.0, 1.0);
        // Crece rápido al principio y después se expande despacio.
        let size = particle.size.0 + (particle.size.1 - particle.size.0) * (1.0 - (1.0 - life).powi(3));
        let fade = if particle.weight >= 1.0 { 1.0 - life.powi(4) } else { (1.0 - life).powf(1.3) };
        let alpha = particle.alpha * fade;
        if particle.streak > 0.0 {
            let tail = particle.position - particle.velocity * particle.streak;
            let axis = (particle.position - tail) / 2.0;
            let side = axis.cross(view.translation - particle.position).normalize_or_zero() * size;
            let axis = axis + axis.normalize_or_zero() * size;
            self.quad((particle.position + tail) / 2.0, side, axis, particle.color, alpha);
        } else {
            let turn = view.rotation * Quat::from_rotation_z(particle.spin);
            self.quad(particle.position, turn * Vec3::X * size, turn * Vec3::Y * size, particle.color, alpha);
        }
    }

    fn mesh(mut self) -> Mesh {
        if self.positions.is_empty() {
            // Una malla vacía no se puede subir a la placa de video.
            self.quad(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.0);
        }
        let count = self.positions.len() as u32;
        let indices = (0..count).step_by(4).flat_map(|i| [i, i + 1, i + 2, i, i + 2, i + 3]).collect();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![Vec3::Y; self.positions.len()])
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
            .with_inserted_indices(Indices::U32(indices))
    }
}

fn draw(
    fixed: Res<Time<Fixed>>,
    mut particles: ResMut<Particles>,
    projectiles: Query<&Projectile>,
    camera: Single<&Transform, With<Camera3d>>,
    canvas: Res<Canvas>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let view = *camera;
    let ahead = view.forward();
    let depth = |particle: &Particle| (particle.position - view.translation).dot(*ahead);
    // El humo se pinta de atrás hacia adelante.
    particles.smoke.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
    let mut smoke = Brush::default();
    let mut glow = Brush::default();
    particles.smoke.iter().for_each(|particle| smoke.particle(particle, view));
    particles.glow.iter().for_each(|particle| glow.particle(particle, view));

    let late = fixed.overstep_fraction();
    for projectile in &projectiles {
        // La trazadora se apaga de a poco al final de su alcance. Las demás balas dejan apenas un trazo pálido, que hace ver
        // la cadencia real de la ametralladora.
        let (range, strength, color) = match projectile.tracer_range {
            Some(range) => (range, 1.0, TRACER),
            None => (350.0, 0.16, WAKE),
        };
        let burn = ((range - projectile.travelled) / 60.0).clamp(0.0, 1.0) * strength;
        if burn == 0.0 || projectile.trail.len() < 2 {
            continue;
        }
        let trail = &projectile.trail;
        let last = trail.len() - 1;
        // La cabeza se ubica entre los dos últimos pasos, según el instante que se dibuja.
        let point = |i: usize| if i == 0 { trail[0] } else { trail[i - 1].lerp(trail[i], late) };
        // La bala de fusil deja un trazo un poco más corto y más fino que el proyectil de 2 cm.
        let (tail, bulk) = if projectile.caliber > 0.015 { (11.0, 1.0) } else { (8.0, 0.85) };
        let end = |i: usize| {
            let fresh = (i as f32 + tail - last as f32) / tail;
            let position = point(i);
            let width = (projectile.caliber * 1.6).max(position.distance(view.translation) * MIN_GLOW * bulk);
            (position, width * (0.5 + 0.5 * fresh.max(0.0)), burn * fresh.max(0.0).powi(2) * 0.55)
        };
        for i in 1..=last {
            glow.ribbon([end(i - 1), end(i)], view.translation, color);
        }
        if projectile.tracer_range.is_none() {
            continue;
        }
        let (head, width, _) = end(last);
        let turn = view.rotation;
        glow.quad(head, turn * Vec3::X * width * 2.6, turn * Vec3::Y * width * 2.6, TRACER, burn);
    }
    for (handle, brush) in [(&canvas.smoke, smoke), (&canvas.glow, glow)] {
        // Si el asset no está, no hay nada que dibujar.
        let _ = meshes.insert(handle, brush.mesh());
    }
}
