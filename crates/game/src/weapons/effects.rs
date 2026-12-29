//! Lo que se ve al disparar: trazadoras, fogonazos, tierra levantada y chispas. Cómo se dibujan está en `particles.rs`.

use armor::Verdict;
use bevy::prelude::*;

use super::{Dice, Fired, Impact, Projectile, Surface};
use crate::{
    camera::{self, Orbit},
    particles::{DrawParticles, Particle, Particles, Streaks},
    terrain::Terrain,
};

/// Grosor aparente mínimo de una trazadora, como fracción de la distancia, para que se vea de lejos.
const MIN_GLOW: f32 = 0.0011;

// Colores en luz lineal. Los que pasan de 1 encandilan.
const SAND: Vec3 = Vec3::new(1.05, 0.65, 0.30);
const CLOD: Vec3 = Vec3::new(0.20, 0.14, 0.09);
const STONE: Vec3 = Vec3::new(0.90, 0.68, 0.46);
/// Revoque y ladrillo molidos.
const PLASTER: Vec3 = Vec3::new(0.95, 0.86, 0.74);
/// Tierra húmeda de campo.
const LOAM: Vec3 = Vec3::new(0.46, 0.35, 0.23);
const SMOKE: Vec3 = Vec3::new(0.88, 0.66, 0.45);
const SOOT: Vec3 = Vec3::new(0.13, 0.105, 0.085);
const FLAME: Vec3 = Vec3::new(9.0, 4.2, 1.2);
const SPARK: Vec3 = Vec3::new(14.0, 7.5, 2.6);
const TRACER: Vec3 = Vec3::new(14.0, 5.0, 0.9);

const WAKE: Vec3 = Vec3::new(3.0, 2.6, 2.1);

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Streaks>()
            .add_systems(Update, (emit, trace_shots).chain().after(camera::CameraSet).before(DrawParticles));
    }
}

/// Convierte tiros e impactos en partículas.
fn emit(
    mut fired: MessageReader<Fired>,
    mut impacts: MessageReader<Impact>,
    mut particles: ResMut<Particles>,
    terrain: Option<Res<Terrain>>,
    // Azar propio: lo que se ve no tiene que cambiar dónde pegan los tiros.
    mut dice: Local<Dice>,
) {
    let dice = &mut *dice;
    let soil = if terrain.is_some_and(|terrain| terrain.green()) { LOAM } else { SAND };
    for shot in fired.read() {
        muzzle_blast(&mut particles, dice, shot);
    }
    for impact in impacts.read() {
        let up = (impact.normal + Vec3::Y * 0.6).normalize();
        // Tamaño relativo a un perforante de 2 cm a media distancia.
        let scale = ((impact.energy + impact.explosive * 4600.0) / 20_000.0).powf(0.33);
        match impact.surface {
            Surface::Sand => dust(&mut particles, dice, impact, up, soil, scale),
            Surface::Rock => {
                dust(&mut particles, dice, impact, up, STONE, scale * 0.8);
                sparks(&mut particles, dice, impact, 5, scale);
            }
            Surface::Masonry => {
                // La pared se deshace en polvo, que sale para el lado del que vino el tiro.
                dust(&mut particles, dice, impact, impact.normal, PLASTER, scale * 0.9);
                puffs(&mut particles, dice, impact.point, impact.normal * 1.6, 5, PLASTER, 0.9 * scale, 0.5);
                sparks(&mut particles, dice, impact, 2, scale);
            }
            Surface::Steel => {
                let through = impact.report.as_ref().is_some_and(|report| report.verdict == Verdict::Penetrated);
                let count = (10.0 + 22.0 * scale) * if through { 0.5 } else { 1.0 };
                sparks(&mut particles, dice, impact, count as usize, scale);
                if through {
                    puffs(&mut particles, dice, impact.point, impact.normal * 1.2, 4, SOOT, 0.45, 0.5);
                }
                particles.glow.push(flash(impact.point + impact.normal * 0.05, 0.34 * scale, 0.05, SPARK));
                puffs(&mut particles, dice, impact.point, impact.normal * 1.5, 3, SMOKE, 0.4 * scale, 0.35);
            }
            Surface::Air => {}
        }
        if impact.explosive > 0.0 {
            // Respecto de los 6,2 g de explosivo de una de 2 cm: el radio crece con la raíz cúbica.
            let size = (impact.explosive / 6.2).cbrt();
            particles.glow.push(flash(impact.point + impact.normal * 0.15 * size, 1.1 * size, 0.07 * size.sqrt(), FLAME));
            let count = (9.0 * size) as usize;
            puffs(&mut particles, dice, impact.point, impact.normal * 2.0 * size.sqrt(), count, SOOT, size, 0.6);
            sparks(&mut particles, dice, impact, (16.0 * size) as usize, size.sqrt());
        }
    }
}

pub fn flash(position: Vec3, radius: f32, life: f32, color: Vec3) -> Particle {
    Particle { position, life, size: (radius, radius * 0.6), color, alpha: 1.0, ..default() }
}

fn muzzle_blast(particles: &mut Particles, dice: &mut Dice, shot: &Fired) {
    let big = shot.caliber > 0.015;
    // De un cañón de 2 cm para arriba, el fogonazo crece algo menos que el calibre.
    let scale = if big { (shot.caliber / 0.02).powf(0.8) } else { 0.4 };
    for i in 0..3 {
        let reach = (0.10 + 0.22 * i as f32) * scale;
        let radius = (0.30 - 0.07 * i as f32) * scale * dice.range(0.8, 1.25);
        let mut fire = flash(shot.muzzle + shot.direction * reach, radius, 0.035 * scale.max(1.0).sqrt(), FLAME);
        fire.velocity = shot.carrier;
        particles.glow.push(fire);
    }
    let (count, alpha) = if big { ((5.0 * scale) as usize, 0.30) } else { (1, 0.16) };
    for _ in 0..count {
        particles.smoke.push(Particle {
            position: shot.muzzle + shot.direction * dice.range(0.1, 0.5) * scale,
            velocity: shot.carrier
                + shot.direction * dice.range(3.0, 11.0) * scale.max(1.0).sqrt() * scale.min(1.0)
                + dice.ball() * 1.2 * scale,
            life: dice.range(0.7, 1.5) * scale.max(1.0).sqrt(),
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
            color: if color == SAND || color == LOAM { CLOD } else { color * 0.6 },
            alpha: 1.0,
            drag: 0.4,
            weight: 1.0,
            streak: 0.012,
            solid: true,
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

/// Trazadoras y estelas de las balas.
fn trace_shots(
    fixed: Res<Time<Fixed>>,
    mut streaks: ResMut<Streaks>,
    projectiles: Query<&Projectile>,
    view: Single<&Transform, With<Orbit>>,
) {
    let glow = &mut streaks.0;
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
}
