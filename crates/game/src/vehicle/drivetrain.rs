//! Motor, transmisión y frenos, manejados por un conductor automático.
//!
//! El jugador pide una velocidad y un giro, y el conductor lleva cada oruga hasta ahí de a poco, con la fuerza que dan
//! el motor y los frenos. Se dobla como en los tanques de la época: la oruga de adentro se frena y la de afuera empuja;
//! parado, gira sobre la oruga frenada. El Abrams, además, gira en el lugar, con una oruga para cada lado (`pivots`): los de la
//! época no podían.
//!
//! Los cambios de marcha no cortan el empuje: simulados con corte, cada uno sacudía el tanque y se volvía incómodo de
//! manejar. La marcha y las vueltas del motor se calculan igual, para los indicadores y el sonido.

use std::f32::consts::TAU;

use super::{
    Fitness,
    spec::{EngineSpec, TankSpec},
};
use crate::physics::GRAVITY;

/// Velocidad de la única oruga que queda, en m/s: el tanque gira alrededor de la otra. ESTIMADO.
const LIMP: f32 = 1.1;
/// Lo que se hunden y frenan las ruedas que se quedaron sin oruga, como fracción del peso del tanque. ESTIMADO.
const BARE_WHEELS: f32 = 0.25;

/// Pedido del jugador (o de la IA).
#[derive(bevy::prelude::Component, Clone, Copy, Default, Debug)]
pub struct Driver {
    /// Velocidad pedida, como fracción de la máxima: −1 marcha atrás, 1 adelante. Contra el sentido de marcha, frena.
    pub throttle: f32,
    /// −1 izquierda, 1 derecha.
    pub steer: f32,
}

/// Lo que la transmisión le hace a cada oruga (0 izquierda, 1 derecha), en newtons.
#[derive(Clone, Copy, Default, Debug)]
pub struct TrackDrive {
    /// Fuerza del motor; positiva hacia adelante.
    pub force: [f32; 2],
    /// Fuerza máxima del freno, que se opone al movimiento.
    pub brake: [f32; 2],
}

#[derive(Clone, Default, Debug)]
pub struct Drivetrain {
    /// 0 punto muerto, −1 marcha atrás.
    pub gear: i32,
    pub rpm: f32,
    /// Velocidad que el conductor busca en este momento, en m/s. Se acerca de a poco a la pedida.
    cruise: f32,
    /// Giro que busca, en rad/s, positivo a la derecha.
    turn: f32,
    /// Fuerza que ya aprendió que hace falta para avanzar (pendiente, arena) y para doblar, en newtons.
    effort: f32,
    twist: f32,
}

/// Estado del tanque que ve el conductor.
#[derive(Clone, Copy, Default, Debug)]
pub struct Motion {
    /// Velocidad de cada oruga, en m/s.
    pub tracks: [f32; 2],
    /// Velocidad del casco hacia adelante.
    pub speed: f32,
    /// Giro hacia la derecha, en rad/s.
    pub yaw_rate: f32,
}

impl EngineSpec {
    /// Par a pleno acelerador, en N·m.
    pub fn full_torque(&self, rpm: f32) -> f32 {
        let points = &self.torque;
        if rpm >= self.max_rpm {
            // El regulador corta apenas se pasa de vueltas.
            return points.last().map_or(0.0, |p| p.1) * (1.0 - (rpm / self.max_rpm - 1.0) / 0.04).max(0.0);
        }
        match points.iter().position(|p| p.0 >= rpm) {
            None => points.last().map_or(0.0, |p| p.1),
            Some(0) => points[0].1,
            Some(i) => {
                let ((r0, t0), (r1, t1)) = (points[i - 1], points[i]);
                t0 + (t1 - t0) * (rpm - r0) / (r1 - r0)
            }
        }
    }
}

/// Se acerca a un valor sin pasarse de un paso máximo.
fn approach(value: f32, target: f32, step: f32) -> f32 {
    value + (target - value).clamp(-step, step)
}

impl Drivetrain {
    /// Velocidad de la marcha a máximas rpm, en m/s.
    fn gear_speed(spec: &TankSpec, gear: i32) -> f32 {
        let kmh = if gear < 0 { spec.gearbox.reverse } else { spec.gearbox.forward[gear.max(1) as usize - 1] };
        kmh / 3.6
    }

    /// Fuerza máxima del motor en las orugas a esta velocidad, con la marcha que más convenga.
    fn pull(spec: &TankSpec, speed: f32, power: f32) -> f32 {
        let max_power = spec.engine.full_torque(spec.engine.max_rpm) * spec.engine.max_rpm * TAU / 60.0;
        let first = Self::gear_speed(spec, 1);
        // Entre marcha y marcha el motor no siempre está en su mejor régimen: rinde un poco menos que el máximo.
        power * max_power * spec.gearbox.efficiency * 0.9 / speed.abs().max(first / spec.gearbox.converter)
    }

    pub fn update(&mut self, spec: &TankSpec, driver: &Driver, motion: &Motion, fitness: &Fitness, dt: f32) -> TrackDrive {
        let handling = &spec.handling;
        let power = fitness.power;
        let mut throttle = driver.throttle.clamp(-1.0, 1.0);
        let mut steer = driver.steer.clamp(-1.0, 1.0);
        if fitness.tracks != [true; 2] {
            let drive = self.limp(spec, throttle, steer, motion, fitness, dt);
            self.shift(spec, motion, fitness.engine, dt);
            return drive;
        }
        if power == 0.0 {
            // Sin fuerza se deja llevar: puede frenar y, mientras ruede, doblar.
            throttle = if throttle * motion.speed < 0.0 { throttle } else { 0.0 };
            steer = if motion.speed.abs() > 0.8 { steer } else { 0.0 };
        }

        let before = self.cruise;
        // Velocidad: acelera, frena o se deja llevar, siempre de a poco.
        let vigour = (0.35 + 0.65 * power) * fitness.driving;
        let top = if throttle < 0.0 { spec.gearbox.reverse } else { handling.top_speed } / 3.6 * vigour;
        let wanted = throttle * top;
        let speeding_up = wanted * self.cruise >= 0.0 && wanted.abs() > self.cruise.abs();
        let rate = if speeding_up {
            handling.acceleration * vigour
        } else if wanted * self.cruise < 0.0 {
            handling.braking
        } else {
            handling.coasting
        };
        // Cerca de la velocidad pedida afloja, para llegar sin pasarse.
        let rate = rate.min(1.2 * (wanted - self.cruise).abs() + 0.15);
        self.cruise = approach(self.cruise, wanted, rate * dt);
        // Si el tanque no puede seguirlo (cuesta, choque), el conductor no se adelanta más que esto.
        let lead = if speeding_up { 0.8 } else { 0.3 };
        self.cruise = self.cruise.clamp(motion.speed.min(0.0) - lead, motion.speed.max(0.0) + lead);

        // Giro: marcha atrás, la cola va hacia el lado pedido, como en un auto.
        let limit = handling.max_yaw_rate.to_radians().min(handling.max_lateral_acceleration / motion.speed.abs().max(0.1));
        let backing = self.cruise < -0.15;
        let wanted_turn = steer * limit * fitness.driving * if backing { -1.0 } else { 1.0 };
        self.turn = approach(self.turn, wanted_turn, handling.yaw_acceleration.to_radians() * dt);

        let parked = throttle == 0.0 && self.cruise.abs() < 0.05 && self.turn.abs() < 0.01 && motion.speed.abs() < 0.5;
        if parked {
            (self.effort, self.twist) = (0.0, 0.0);
            self.shift(spec, motion, fitness.engine, dt);
            return TrackDrive { force: [0.0; 2], brake: [spec.brake_force; 2] };
        }

        // Avance y giro se controlan por separado: cada uno corrige su error y aprende la fuerza que hace falta.
        let direction = if backing { -1.0 } else { 1.0 };
        let half_tread = spec.track.center_x;
        // Parado, girar sobre la oruga frenada mueve el centro del tanque.
        let center = if handling.pivots { self.cruise } else { self.cruise.abs().max(self.turn.abs() * half_tread) * direction };
        let speed = (motion.tracks[0] + motion.tracks[1]) / 2.0;
        let limit = Self::pull(spec, speed, power);
        let gap = center - speed;
        let gain = spec.mass * 2.5;
        self.effort = (self.effort + gap * gain * 1.2 * dt).clamp(-limit, limit);
        // Lo que pide el propio peso para acelerar se pone de entrada, sin esperar al error.
        let launch = spec.mass * (self.cruise - before) / dt;
        let push = (gap * gain + self.effort + launch.clamp(-limit, limit)).clamp(-2.0 * spec.brake_force, limit);

        // Fuerza de una oruga contra la otra. Tiene por tope el agarre: más que eso solo las haría patinar.
        // Para girar en el lugar hay que barrer la arena con las dos: hace falta casi todo.
        let grip = spec.mass * GRAVITY * if handling.pivots { 0.7 } else { 0.5 };
        let yaw_gap = self.turn - motion.yaw_rate;
        let yaw_gain = spec.yaw_inertia() * 4.0 / half_tread;
        self.twist = (self.twist + yaw_gap * yaw_gain * 3.0 * dt).clamp(-grip, grip);
        if steer == 0.0 {
            // Al enderezar va soltando el freno de a poco, sin pasarse para el otro lado.
            self.twist *= (-dt * 6.0).exp();
        }
        let twist = (yaw_gap * yaw_gain + self.twist).clamp(-grip, grip);
        let mut force = [(push + twist) / 2.0, (push - twist) / 2.0];
        // Para dónde va cada oruga. Al girar en el lugar, una para cada lado.
        let spin = self.turn * half_tread;
        let ways =
            [spin, -spin].map(|own| if spec.handling.pivots && spin.abs() > center.abs() { own.signum() } else { direction });
        // Las cajas que giran en el lugar no pierden en el freno lo que retienen de la oruga de adentro: se lo pasan a la de afuera.
        let passed_on = |force: [f32; 2], side: usize| {
            let kept = if handling.pivots { (-force[1 - side] * ways[1 - side]).max(0.0) } else { 0.0 };
            kept * (motion.tracks[1 - side].abs() / motion.tracks[side].abs().max(1.0)).min(1.0)
        };
        // Si a la de afuera no le alcanza el motor, dobla igual: frena más la de adentro y pierde velocidad.
        for side in 0..2 {
            let excess = (force[side] * ways[side] - Self::pull(spec, motion.tracks[side], power) - passed_on(force, side))
                .max(0.0)
                * ways[side];
            force[side] -= excess;
            if ways[0] == ways[1] {
                force[1 - side] -= excess;
            }
        }

        // Lo que va a favor de la marcha lo pone el motor, con su potencia repartida; lo que va en contra, el freno.
        let mut drive = TrackDrive::default();
        let along = [0, 1].map(|side| (force[side] * ways[side]).max(0.0));
        let faster = motion.tracks[0].abs().max(motion.tracks[1].abs());
        let spare = passed_on(force, 0) + passed_on(force, 1);
        let share = ((Self::pull(spec, faster, power) + spare) / (along[0] + along[1]).max(1.0)).min(1.0);
        for side in 0..2 {
            drive.force[side] = along[side] * ways[side] * share;
            drive.brake[side] = (-force[side] * ways[side]).clamp(0.0, spec.brake_force);
        }
        self.shift(spec, motion, fitness.engine, dt);
        drive
    }

    /// Con una oruga cortada: la que queda empuja, y el tanque gira alrededor de las ruedas desnudas. Con las dos, no se mueve.
    fn limp(&mut self, spec: &TankSpec, throttle: f32, steer: f32, motion: &Motion, fitness: &Fitness, dt: f32) -> TrackDrive {
        (self.cruise, self.turn, self.twist) = (motion.speed, motion.yaw_rate, 0.0);
        let mut drive = TrackDrive { force: [0.0; 2], brake: [BARE_WHEELS * spec.mass * GRAVITY; 2] };
        let Some(side) = fitness.tracks.iter().position(|&whole| whole) else { return drive };
        // Para doblar a la derecha empuja la izquierda, o retrocede la derecha.
        let toward = if side == 0 { steer } else { -steer };
        let wanted = (throttle + toward).clamp(-1.0, 1.0) * LIMP * fitness.driving;
        let speed = motion.tracks[side];
        if wanted == 0.0 || fitness.power == 0.0 {
            self.effort = 0.0;
            drive.brake[side] = spec.brake_force;
            return drive;
        }
        // El motor entero va a una sola oruga, hasta donde agarra.
        let limit = Self::pull(spec, speed, fitness.power).min(0.5 * spec.mass * GRAVITY);
        let gain = spec.mass * 1.5;
        self.effort = (self.effort + (wanted - speed) * gain * 1.2 * dt).clamp(-limit, limit);
        drive.force[side] = ((wanted - speed) * gain + self.effort).clamp(-limit, limit);
        drive.brake[side] = 0.0;
        drive
    }

    /// Marcha y vueltas del motor que corresponden a la velocidad.
    fn shift(&mut self, spec: &TankSpec, motion: &Motion, running: bool, dt: f32) {
        let engine = &spec.engine;
        // Manda la oruga más rápida: la otra puede estar frenada para doblar.
        let speed = if motion.tracks[0].abs() > motion.tracks[1].abs() { motion.tracks[0] } else { motion.tracks[1] };
        let rpm_in = |gear: i32| speed.abs() / Self::gear_speed(spec, gear) * engine.max_rpm;
        if speed.abs() < 0.1 {
            self.gear = 0;
        } else if speed < 0.0 {
            self.gear = -1;
        } else {
            self.gear = self.gear.max(1);
            if self.gear < spec.gearbox.forward.len() as i32 && rpm_in(self.gear) > 0.88 * engine.max_rpm {
                self.gear += 1;
            } else if self.gear > 1 && rpm_in(self.gear - 1) < 0.75 * engine.max_rpm {
                self.gear -= 1;
            }
        }
        let target = if self.gear == 0 { engine.idle_rpm } else { rpm_in(self.gear).clamp(engine.idle_rpm, engine.max_rpm) };
        let target = if running { target } else { 0.0 };
        self.rpm += (target - self.rpm) * (1.0 - (-dt * 6.0).exp());
    }
}
