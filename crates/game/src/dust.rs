//! Polvo que levantan las orugas y humo de los escapes.
//!
//! Desde lejos, la polvareda delata a un tanque en movimiento antes de que se lo distinga: pasa con los Sherman que patrullan y
//! pasa con el jugador.

use bevy::prelude::*;

use crate::{
    camera::{CameraSet, Orbit},
    damage::{Damage, fate::Dying},
    particles::{DrawParticles, Particle, Particles},
    terrain::Terrain,
    vehicle::{Driver, Tank, VehicleState},
    weapons::Dice,
};

// Colores en luz lineal, como los del resto de las partículas.
const DUST: Vec3 = Vec3::new(0.86, 0.60, 0.36);
const CLOD: Vec3 = Vec3::new(0.42, 0.28, 0.16);
/// La tierra húmeda del campo levanta menos polvo, y más oscuro.
const LOAM: Vec3 = Vec3::new(0.50, 0.41, 0.31);
const DAMP: f32 = 0.5;
const HAZE: Vec3 = Vec3::new(0.36, 0.35, 0.35);
const RICH: Vec3 = Vec3::new(0.12, 0.115, 0.11);

/// Metros de oruga que pasan por el suelo por cada nube.
const SPACING: f32 = 0.30;
/// Velocidad, en m/s, con la que la polvareda llega a su tamaño normal.
const FULL_SPEED: f32 = 6.0;
/// Más lejos que esto de la cámara salen la mitad de las nubes, más grandes.
const FAR: f32 = 160.0;

pub struct DustPlugin;

impl Plugin for DustPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (start, (raise_dust, blow_exhaust)).chain().after(CameraSet).before(DrawParticles));
    }
}

/// Lo que cada tanque tiene pendiente de soltar.
#[derive(Component, Default)]
struct Plume {
    dust: [f32; 2],
    clods: [f32; 2],
    exhaust: f32,
    /// Esfuerzo del motor, suavizado: al acelerar de golpe sale más oscuro.
    load: f32,
}

fn start(mut commands: Commands, tanks: Query<Entity, (With<Tank>, Without<Plume>)>) {
    for tank in &tanks {
        commands.entity(tank).insert(Plume::default());
    }
}

/// Cuántas salen ahora de lo que se fue acumulando.
fn due(owed: &mut f32, rate: f32) -> usize {
    // Si el juego se traba, no suelta todo junto.
    *owed = (*owed + rate).min(12.0);
    let count = owed.floor();
    *owed -= count;
    count as usize
}

fn raise_dust(
    time: Res<Time>,
    mut dice: Local<Dice>,
    mut particles: ResMut<Particles>,
    terrain: Option<Res<Terrain>>,
    camera: Single<&Transform, With<Orbit>>,
    mut tanks: Query<(&Tank, &VehicleState, &Transform, &mut Plume), Without<Orbit>>,
) {
    let (dt, dice) = (time.delta_secs(), &mut *dice);
    let (soil, dry) = if terrain.is_some_and(|terrain| terrain.green()) { (LOAM, DAMP) } else { (DUST, 1.0) };
    for (Tank(spec), state, place, mut plume) in &mut tanks {
        if state.grounded == 0 {
            continue;
        }
        let track = &spec.track;
        let distance = camera.translation.distance(place.translation);
        let (count, bulk) = if distance > FAR { (0.5, 1.35) } else { (1.0, 1.0) };
        // Los más pesados y de oruga más ancha levantan más.
        let bulk = bulk * (track.width / 0.35).powf(0.4);
        let ahead = place.forward();
        for side in 0..2 {
            let speed = state.tracks[side].speed;
            let outward = if side == 0 { -1.0 } else { 1.0 };
            // El suelo de adentro avanza menos al doblar: la diferencia es lo que la oruga raspa.
            let over_ground = state.motion.speed - outward * state.motion.yaw_rate * track.center_x;
            let scrape = (speed - over_ground).abs() + state.motion.yaw_rate.abs() * track.contact_length * 0.35;
            let strength = ((speed.abs() + scrape) / FULL_SPEED).min(1.4);
            if strength < 0.05 {
                continue;
            }
            let rate = (speed.abs() + 1.6 * scrape) / SPACING * dt * count * particles.density;
            // La cola de la oruga, según para dónde va.
            let [front, rear] = spec.track_ends();
            let tail = if speed >= 0.0 { rear.1 } else { front.1 };
            for _ in 0..due(&mut plume.dust[side], rate) {
                // Sobre todo atrás, y algo a lo largo de toda la oruga.
                let z = if dice.range(0.0, 1.0) < 0.6 { tail } else { dice.range(-0.5, 0.5) * track.contact_length };
                let x = outward * (track.center_x + dice.range(-0.4, 0.7) * track.width);
                let at = place.transform_point(Vec3::new(x, 0.10, z + dice.range(-0.3, 0.3)));
                // El tanque arrastra el aire que tiene alrededor.
                let dragged = *ahead * state.motion.speed * dice.range(0.10, 0.45);
                let spread = place.right() * outward * dice.range(0.0, 0.9) * strength;
                particles.smoke.push(Particle {
                    position: at,
                    velocity: dragged + spread + Vec3::Y * dice.range(0.3, 2.1) * strength + dice.ball() * 0.5 * strength,
                    life: dice.range(2.6, 7.0) * (0.6 + 0.4 * strength),
                    size: (0.26 * bulk, dice.range(0.9, 2.5) * (0.35 + 0.65 * strength) * bulk),
                    color: soil * dice.range(0.9, 1.08),
                    alpha: dry * dice.range(0.34, 0.66) * (0.25 + 0.75 * strength),
                    drag: 1.3,
                    weight: -0.004,
                    spin: dice.range(-3.1, 3.1),
                    ..default()
                });
            }
            // Terrones que despide la oruga al despegarse del suelo. De lejos no se ven.
            let rate = (speed.abs() - 1.5).max(0.0) * 5.0 * dt * particles.density;
            if distance > 90.0 {
                continue;
            }
            for _ in 0..due(&mut plume.clods[side], rate) {
                let x = outward * (track.center_x + dice.range(-0.5, 0.5) * track.width);
                let back = -*ahead * speed.signum();
                let throw = speed.abs() * dice.range(0.15, 0.55);
                let size = dice.range(0.010, 0.034);
                particles.smoke.push(Particle {
                    position: place.transform_point(Vec3::new(x, 0.12, tail)),
                    velocity: *ahead * state.motion.speed * 0.8
                        + (back * 0.8 + Vec3::Y * dice.range(0.5, 1.4)) * throw
                        + dice.ball() * 0.5,
                    life: dice.range(0.45, 0.8),
                    size: (size, size),
                    color: CLOD * dice.range(0.7, 1.2),
                    alpha: 1.0,
                    drag: 0.3,
                    weight: 1.0,
                    streak: 0.01,
                    solid: true,
                    ..default()
                });
            }
        }
    }
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn blow_exhaust(
    time: Res<Time>,
    mut dice: Local<Dice>,
    mut particles: ResMut<Particles>,
    camera: Single<&Transform, With<Orbit>>,
    mut tanks: Query<(&Tank, &VehicleState, &Driver, &Transform, Option<&Damage>, &mut Plume), (Without<Dying>, Without<Orbit>)>,
) {
    let (dt, dice) = (time.delta_secs(), &mut *dice);
    for (Tank(spec), state, driver, place, damage, mut plume) in &mut tanks {
        if camera.translation.distance(place.translation) > FAR || !damage.is_none_or(Damage::engine_runs) {
            continue;
        }
        let engine = &spec.engine;
        let revs = ((state.drivetrain.rpm - engine.idle_rpm) / (engine.max_rpm - engine.idle_rpm)).clamp(0.0, 1.0);
        let effort = driver.throttle.abs().max(driver.steer.abs());
        // Lo que se le pide de golpe, hasta que el motor lo alcanza, sale como mezcla rica.
        let surge = (effort - plume.load).clamp(0.0, 1.0);
        plume.load += (effort - plume.load) * (1.0 - (-dt * 1.4).exp());
        let work = 0.35 * revs + 0.65 * effort;
        let rate = (7.0 + 13.0 * work) * dt * particles.density / engine.exhaust.len() as f32;
        for _ in 0..due(&mut plume.exhaust, rate) {
            for pipe in &engine.exhaust {
                let way = place.rotation * Vec3::from(pipe.toward).normalize();
                particles.smoke.push(Particle {
                    position: place.transform_point(pipe.at.into()),
                    velocity: place.forward() * state.motion.speed
                        + way * dice.range(1.2, 2.2) * (1.0 + 1.6 * work)
                        + dice.ball() * 0.25,
                    life: dice.range(0.8, 1.7),
                    size: (0.045, dice.range(0.28, 0.5) * (1.0 + 0.5 * work)),
                    color: HAZE.lerp(RICH, (1.6 * surge).min(1.0)),
                    alpha: 0.10 + 0.12 * work + 0.38 * surge,
                    drag: 2.4,
                    weight: -0.05,
                    spin: dice.range(-3.1, 3.1),
                    ..default()
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::spec::TankSpec;
    use std::{sync::Arc, time::Duration};

    /// Nubes de polvo que levanta un tanque en un segundo a una velocidad dada.
    fn clouds(speed: f32) -> usize {
        let mut state = VehicleState { grounded: 10, ..default() };
        state.motion.speed = speed;
        state.tracks.iter_mut().for_each(|track| track.speed = speed);
        let mut app = App::new();
        app.init_resource::<Particles>().init_resource::<Time>().add_systems(Update, (start, raise_dust).chain());
        app.world_mut().spawn((Orbit { yaw: 0.0, pitch: 0.0, distance: 20.0 }, Transform::from_xyz(0.0, 5.0, 20.0)));
        app.world_mut().spawn((Tank(Arc::new(TankSpec::sherman())), state, Transform::default()));
        for _ in 0..60 {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_micros(16_667));
            app.update();
        }
        app.world().resource::<Particles>().smoke.iter().filter(|particle| !particle.solid).count()
    }

    #[test]
    fn dust_grows_with_speed_and_a_parked_tank_raises_none() {
        let [parked, slow, fast] = [0.0, 2.0, 7.0].map(clouds);
        assert_eq!(parked, 0);
        assert!((8..20).contains(&slow) && fast > 3 * slow, "{slow} {fast}");
    }
}
