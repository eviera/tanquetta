//! Fuerzas entre el tanque y el suelo.
//!
//! Cada rueda apoya con un resorte y un amortiguador. Las ruedas de los extremos, además, tocan lo que tienen adelante
//! o atrás: así la oruga trepa. El agarre sale de cuánto se deforma el suelo bajo la oruga (Janosi y Hanamoto): crece
//! con el patinaje y tiene por tope el peso que carga cada apoyo. Todo lo demás (cabeceo al frenar, balanceo al doblar,
//! pendientes que no se pueden subir) resulta de estas fuerzas.

use std::sync::Arc;

use avian3d::prelude::*;
use bevy::prelude::*;

use super::{
    drivetrain::{Driver, Drivetrain, Motion},
    spec::{Soil, TankSpec},
};
use crate::physics::{GRAVITY, Layer};

/// Radio de la esfera con que cada rueda busca el suelo.
const PROBE_RADIUS: f32 = 0.24;
/// Cuánto por encima de su lugar empieza a buscar.
const PROBE_LIFT: f32 = 0.35;
/// Ángulos, desde adelante hacia abajo, en que tocan las ruedas de los extremos.
const END_ANGLES: [f32; 4] = [0.0, 30.0, 60.0, 90.0];
/// Divisiones del paso para la oruga, que es mucho más rígida que el casco.
const TRACK_SUBSTEPS: usize = 4;

#[derive(Component, Clone)]
pub struct Tank(pub Arc<TankSpec>);

#[derive(Component, Default, Debug)]
pub struct VehicleState {
    pub drivetrain: Drivetrain,
    /// Izquierda y derecha.
    pub tracks: [TrackState; 2],
    pub motion: Motion,
    /// Apoyos que tocan el suelo.
    pub grounded: usize,
}

#[derive(Default, Debug, Clone)]
pub struct TrackState {
    /// Velocidad de la oruga respecto del casco, en m/s, positiva hacia adelante.
    pub speed: f32,
    /// Recorrido acumulado, en metros.
    pub travel: f32,
    /// Cuánto subió cada rueda respecto de su lugar en reposo.
    pub wheel_lift: Vec<f32>,
    /// Deformación del suelo bajo cada apoyo, en metros y en el mundo.
    shear: Vec<Vec3>,
}

/// Un punto de la oruga que toca el suelo en este paso.
struct Contact {
    slot: usize,
    point: Vec3,
    normal: Vec3,
    /// Hacia donde empuja al casco cuando la oruga avanza, y hacia el costado.
    forward: Vec3,
    side: Vec3,
    load: f32,
    velocity: Vec3,
    shear: Vec2,
    /// Fuerza media del paso.
    force: Vec2,
}

pub fn drive_tanks(
    time: Res<Time>,
    soil: Res<Soil>,
    spatial: SpatialQuery,
    mut tanks: Query<(&Tank, &Driver, &mut VehicleState, Forces)>,
) {
    let dt = time.delta_secs();
    if dt == 0.0 {
        return;
    }
    let ground = SpatialQueryFilter::from_mask(Layer::Ground);
    let probe = Collider::sphere(PROBE_RADIUS);

    for (Tank(spec), driver, mut state, mut forces) in &mut tanks {
        let state = &mut *state;
        let rotation = forces.rotation();
        let position = forces.position();
        let (up, ahead) = (rotation * Vec3::Y, rotation * Vec3::NEG_Z);
        let to_world = |local: Vec3| position + rotation * local;

        let velocity = forces.linear_velocity();
        let speed = velocity.dot(ahead);
        let motion = &mut state.motion;
        let acceleration = (speed - motion.speed) / dt;
        motion.acceleration += (acceleration - motion.acceleration) * (1.0 - (-dt * 10.0).exp());
        motion.speed = speed;
        motion.yaw_rate = -forces.angular_velocity().dot(up);
        motion.tracks = [state.tracks[0].speed, state.tracks[1].speed];
        let drive = state.drivetrain.update(spec, driver, motion, dt);

        let track = &spec.track;
        let wheels = track.wheels_z.len();
        let spacing = track.contact_length / wheels as f32;
        let (stiffness, damping, preload) = (spec.wheel_stiffness(), spec.wheel_damping(), spec.suspension.static_deflection);
        let mut contacts: [Vec<Contact>; 2] = Default::default();
        state.grounded = 0;

        for side in 0..2 {
            let x = if side == 0 { -track.center_x } else { track.center_x };
            let state_track = &mut state.tracks[side];
            state_track.shear.resize(wheels + 2 * END_ANGLES.len(), Vec3::ZERO);
            state_track.wheel_lift.resize(wheels, 0.0);
            let mut touched = vec![false; state_track.shear.len()];

            let mut add = |slot: usize, point: Vec3, normal: Vec3, push: Vec3, load: f32, shear: &[Vec3]| {
                let Some(forward) = push.reject_from(normal).try_normalize() else { return };
                let side_axis = forward.cross(normal);
                contacts[side].push(Contact {
                    slot,
                    point,
                    forward,
                    side: side_axis,
                    load,
                    normal,
                    velocity: forces.velocity_at_point(point),
                    shear: Vec2::new(shear[slot].dot(forward), shear[slot].dot(side_axis)),
                    force: Vec2::ZERO,
                });
                touched[slot] = true;
            };

            for (i, &z) in track.wheels_z.iter().enumerate() {
                let origin = to_world(Vec3::new(x, PROBE_RADIUS + PROBE_LIFT, z));
                let reach = PROBE_LIFT + preload;
                let config = ShapeCastConfig::from_max_distance(reach);
                let hit = spatial.cast_shape(&probe, origin, Quat::IDENTITY, Dir3::new_unchecked(-up), &config, &ground);
                let lift = hit.as_ref().map_or(-preload, |hit| PROBE_LIFT - hit.distance);
                // La rueda cae a la velocidad que le permite su resorte, no de golpe.
                let shown = &mut state_track.wheel_lift[i];
                *shown = lift.clamp(*shown - 1.5 * dt, spec.suspension.bump_travel.max(*shown)).min(spec.suspension.bump_travel);
                let Some(hit) = hit else { continue };
                // Una pared no carga la rueda: de eso se ocupa el choque del casco.
                let upright = hit.normal1.dot(up);
                if upright < 0.25 {
                    continue;
                }
                let closing = -forces.velocity_at_point(hit.point1).dot(up);
                let mut load = stiffness * (lift + preload) + damping * closing;
                let over = lift - spec.suspension.bump_travel;
                if over > 0.0 {
                    // Tope de goma.
                    load += 6.0 * stiffness * over;
                }
                let load = (load * upright).clamp(0.0, spec.mass * GRAVITY);
                if load > 0.0 {
                    add(i, hit.point1, hit.normal1, ahead, load, &state_track.shear);
                }
            }

            // Rueda motriz (adelante) y tensora (atrás).
            for (end, &(y, z, radius, _)) in [&track.sprocket, &track.idler].into_iter().enumerate() {
                let outward = if end == 0 { ahead } else { -ahead };
                let center = to_world(Vec3::new(x, y, z));
                for (k, angle) in END_ANGLES.iter().enumerate() {
                    let (sin, cos) = angle.to_radians().sin_cos();
                    let direction = outward * cos - up * sin;
                    let Some(hit) = spatial.cast_ray(center, Dir3::new_unchecked(direction), radius, false, &ground) else {
                        continue;
                    };
                    let facing = -hit.normal.dot(direction);
                    if facing < 0.3 {
                        continue;
                    }
                    let point = center + direction * hit.distance;
                    let closing = -forces.velocity_at_point(point).dot(hit.normal);
                    let load = (2.0 * stiffness * (radius - hit.distance) + damping * closing) * facing;
                    let load = load.clamp(0.0, spec.mass * GRAVITY);
                    if load > 0.0 {
                        // Adelante la oruga baja y por eso empuja hacia arriba; atrás, al revés.
                        let push = ahead * sin + if end == 0 { up } else { -up } * cos;
                        let slot = wheels + end * END_ANGLES.len() + k;
                        add(slot, point, hit.normal, push, load, &state_track.shear);
                    }
                }
            }
            for (slot, shear) in state_track.shear.iter_mut().enumerate() {
                if !touched[slot] {
                    *shear = Vec3::ZERO;
                }
            }
            state.grounded += contacts[side].len();
        }

        // Oruga y suelo, en pasos más finos: motor y freno contra el agarre.
        let h = dt / TRACK_SUBSTEPS as f32;
        for _ in 0..TRACK_SUBSTEPS {
            for side in 0..2 {
                let speed = state.tracks[side].speed;
                let (mut reaction, mut weight) = (0.0, 0.0);
                // La oruga pisa suelo intacto por la punta y lo va cargando rueda a rueda, según el sentido de marcha.
                let mut under_wheels = vec![Vec2::ZERO; wheels];
                for contact in contacts[side].iter().filter(|contact| contact.slot < wheels) {
                    under_wheels[contact.slot] = contact.shear;
                }
                for contact in &mut contacts[side] {
                    let upstream = if speed >= 0.0 { contact.slot.checked_sub(1) } else { Some(contact.slot + 1) };
                    let incoming = upstream.filter(|_| contact.slot < wheels).and_then(|slot| under_wheels.get(slot));
                    let incoming = incoming.copied().unwrap_or(Vec2::ZERO);
                    let force = contact.step(&soil, speed, incoming, spacing, h);
                    contact.force += force / TRACK_SUBSTEPS as f32;
                    reaction += force.x;
                    weight += contact.load;
                }
                let mass = track.mass + drive.engine_mass[side];
                let rolling = weight * (soil.rolling_resistance + soil.rolling_resistance_per_speed * speed.abs());
                let free = speed + (drive.force[side] - reaction) * h / mass;
                let friction = (drive.brake[side] + rolling) * h / mass;
                state.tracks[side].speed = free - free.clamp(-friction, friction);
            }
            // El eje común iguala las dos orugas mientras ningún embrague esté suelto.
            let mean = (state.tracks[0].speed + state.tracks[1].speed) / 2.0;
            for track in &mut state.tracks {
                track.speed += (mean - track.speed) * 0.5 * drive.coupling;
            }
        }

        state.motion.ground_force = [0.0; 2];
        for (side, (contacts, track)) in contacts.iter().zip(&mut state.tracks).enumerate() {
            for contact in contacts {
                let force = contact.forward * contact.force.x + contact.side * contact.force.y;
                forces.apply_force_at_point(force + contact.normal * contact.load, contact.point);
                state.motion.ground_force[side] += force.dot(ahead);
                track.shear[contact.slot] = contact.forward * contact.shear.x + contact.side * contact.shear.y;
            }
            track.travel += track.speed * dt;
        }
    }
}

impl Contact {
    /// Avanza la deformación del suelo y devuelve la fuerza sobre el casco (adelante, costado).
    ///
    /// `incoming` es la deformación del suelo que llega desde el apoyo anterior, a `spacing` metros.
    fn step(&mut self, soil: &Soil, track_speed: f32, incoming: Vec2, spacing: f32, dt: f32) -> Vec2 {
        let slip = Vec2::new(self.velocity.dot(self.forward) - track_speed, self.velocity.dot(self.side));
        // El suelo ya deformado queda atrás, bajo el apoyo siguiente, y llega el del apoyo anterior.
        let renewal = (track_speed.abs() / spacing * dt).min(1.0);
        self.shear += slip * dt + (incoming - self.shear) * renewal;
        // Más allá de esto el suelo ya cedió del todo.
        self.shear = self.shear.clamp_length_max(6.0 * soil.shear_length);

        let limit = Vec2::new(soil.grip, soil.side_grip) * self.load;
        let amount = self.shear.length();
        let mobilized = 1.0 - (-amount / soil.shear_length).exp();
        let spring = self.shear.normalize_or_zero() * mobilized;
        // Un poco de amortiguación para que no quede temblando al detenerse.
        let damping = slip * 0.6 / (soil.grip * soil.shear_length * GRAVITY).sqrt() * soil.grip;
        -(spring + damping).clamp_length_max(1.0) * limit
    }
}
