//! Motor, caja de cambios, embragues y frenos, manejados por un conductor automático.
//!
//! Se dobla como en los tanques de la época: soltando el embrague de una oruga y frenándola, mientras la otra empuja.
//! No hay giro en el lugar con las orugas en sentidos opuestos: el Panzer II no podía.

use std::f32::consts::TAU;

use super::spec::{EngineSpec, TankSpec};

/// Pedido del jugador (o de la IA).
#[derive(bevy::prelude::Component, Clone, Copy, Default, Debug)]
pub struct Driver {
    /// −1 marcha atrás, 1 adelante. Contra el sentido de marcha, frena.
    pub throttle: f32,
    /// −1 izquierda, 1 derecha.
    pub steer: f32,
    pub brake: f32,
}

/// Lo que la transmisión le hace a cada oruga (0 izquierda, 1 derecha).
#[derive(Clone, Copy, Default, Debug)]
pub struct TrackDrive {
    /// Fuerza del motor sobre la oruga, en newtons; positiva hacia adelante.
    pub force: [f32; 2],
    pub brake: [f32; 2],
    /// Masa que suma el motor al girar solidario con las orugas, en kg.
    pub engine_mass: [f32; 2],
    /// Cuánto obliga el eje común a que las dos orugas giren igual, de 0 a 1.
    pub coupling: f32,
}

#[derive(Clone, Default, Debug)]
pub struct Drivetrain {
    /// 0 punto muerto, −1 marcha atrás.
    pub gear: i32,
    pub rpm: f32,
    /// Freno de mano puesto: se pone solo al detenerse y se suelta al acelerar.
    parked: bool,
    /// Segundos que faltan para terminar el cambio.
    shifting: f32,
    /// Segundos hasta que el conductor vuelva a considerar subir un cambio.
    patience: f32,
    /// Fuerza que hace falta para mantener la velocidad, filtrada.
    resistance: f32,
    /// La parte que se debe a la pendiente o a empujar algo, y que sigue frenando durante un cambio.
    grade: f32,
}

/// Estado del tanque que ve el conductor.
#[derive(Clone, Copy, Default, Debug)]
pub struct Motion {
    /// Velocidad de cada oruga, en m/s.
    pub tracks: [f32; 2],
    /// Velocidad y aceleración del casco hacia adelante.
    pub speed: f32,
    pub acceleration: f32,
    /// Fuerza total con que el suelo empuja al tanque hacia adelante.
    pub ground_force: [f32; 2],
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

impl Drivetrain {
    /// Velocidad de la marcha a máximas rpm, en m/s; negativa en reversa.
    fn gear_speed(spec: &TankSpec, gear: i32) -> f32 {
        let kmh = match gear {
            0 => 0.0,
            -1 => -spec.gearbox.reverse,
            g => spec.gearbox.forward[g as usize - 1],
        };
        kmh / 3.6
    }

    /// Fuerza en las orugas por cada N·m del motor en esta marcha.
    fn leverage(spec: &TankSpec, gear: i32) -> f32 {
        spec.engine.max_rpm * TAU / 60.0 / Self::gear_speed(spec, gear).abs()
    }

    pub fn update(&mut self, spec: &TankSpec, driver: &Driver, motion: &Motion, dt: f32) -> TrackDrive {
        let engine = &spec.engine;
        let steer = driver.steer.clamp(-1.0, 1.0);
        let amount = steer.abs();
        let mut throttle = driver.throttle.clamp(-1.0, 1.0);
        let track_speed = (motion.tracks[0] + motion.tracks[1]) / 2.0;
        let slow = track_speed.abs() < 0.4 && motion.speed.abs() < 0.5;
        if throttle.abs() < 0.05 {
            throttle = 0.0;
            // Para girar parado, el conductor acelera la oruga de afuera.
            if amount > 0.1 && track_speed.abs() < 1.2 && driver.brake < 0.1 {
                throttle = 0.75 * amount;
            }
        }

        // Pedir lo contrario del sentido de marcha es frenar, hasta casi detenerse.
        let opposing = throttle != 0.0 && motion.speed * throttle.signum() < -0.4;
        let mut brake = driver.brake.clamp(0.0, 1.0);
        if opposing {
            brake = brake.max(throttle.abs());
        }
        self.parked = throttle == 0.0 && (slow || self.parked);
        if self.parked {
            brake = 1.0;
        }
        let push = if brake > 0.05 { 0.0 } else { throttle };

        self.choose_gear(spec, push, motion, track_speed, steer, dt);

        // Oruga de adentro: la del lado pedido, también marcha atrás (la cola va hacia donde se dobla, como en un auto).
        let inner = usize::from(steer > 0.0);
        let mut clutch = [1.0f32; 2];
        clutch[inner] = Self::clutch(amount);

        let engaged = self.gear != 0 && self.shifting <= 0.0 && brake <= 0.05;
        let gear_speed = Self::gear_speed(spec, self.gear);
        let shaft = (clutch[0] * motion.tracks[0] + clutch[1] * motion.tracks[1]) / (clutch[0] + clutch[1]);
        let locked_rpm = if self.gear == 0 { 0.0 } else { (shaft / gear_speed).max(0.0) * engine.max_rpm };

        let mut out = TrackDrive { brake: [brake * spec.brake_force; 2], ..Default::default() };
        let effort = push.abs();
        // Por debajo de estas vueltas el embrague patina para no ahogar el motor.
        let bite = engine.idle_rpm + 700.0 * effort;
        let target_rpm = if engaged { locked_rpm.max(bite) } else { engine.idle_rpm.max(self.rpm - 1500.0 * dt) };
        self.rpm += (target_rpm - self.rpm) * (1.0 - (-dt * 12.0).exp());

        if engaged {
            let torque = if effort > 0.0 {
                engine.full_torque(locked_rpm.max(bite)) * effort
            } else {
                -engine.drag_torque * locked_rpm / engine.max_rpm
            };
            let leverage = Self::leverage(spec, self.gear);
            let force = torque * leverage * spec.gearbox.efficiency * gear_speed.signum();
            let share = clutch[0] + clutch[1];
            for side in 0..2 {
                out.force[side] = force * clutch[side] / share;
                if locked_rpm > bite {
                    out.engine_mass[side] = engine.inertia * leverage * leverage * clutch[side] / share;
                }
            }
            // Un embrague que patina ya no obliga a las dos orugas a ir parejas.
            out.coupling = if amount < 0.02 { 1.0 } else { 0.0 };
        }

        // Freno de la oruga de adentro, regulado para conseguir el giro pedido.
        if amount > 0.02 {
            let limit =
                spec.steering.max_yaw_rate.to_radians().min(spec.steering.max_lateral_acceleration / motion.speed.abs().max(0.1));
            let wanted = amount * limit;
            let actual = motion.yaw_rate * steer.signum() * if self.gear >= 0 { 1.0 } else { -1.0 };
            // Durante un cambio el conductor afloja la palanca: sin motor, el freno lo dejaría clavado.
            let shifting = self.shifting > 0.0 && push != 0.0;
            let demand = if shifting { 0.0 } else { ((wanted - actual) / 0.2).clamp(0.0, 1.0) };
            out.brake[inner] = out.brake[inner].max(demand * spec.brake_force);
        }
        out
    }

    /// Cuánto queda embragada la oruga de adentro según la dirección pedida (0 a 1).
    fn clutch(amount: f32) -> f32 {
        1.0 - (amount * 6.0).min(1.0)
    }

    /// Si la marcha actual no puede con lo que ofrece el terreno.
    fn overloaded(&self, spec: &TankSpec, rpm: f32, push: f32) -> bool {
        let available = spec.engine.full_torque(rpm.max(900.0)) * Self::leverage(spec, self.gear) * spec.gearbox.efficiency;
        self.patience == 0.0 && self.resistance > available * push.abs() * 1.05
    }

    /// Cambios automáticos, con el criterio de un conductor: sube si la marcha siguiente puede con la carga.
    fn choose_gear(&mut self, spec: &TankSpec, push: f32, motion: &Motion, track_speed: f32, steer: f32, dt: f32) {
        self.shifting = (self.shifting - dt).max(0.0);
        self.patience = (self.patience - dt).max(0.0);
        // Al doblar, el motor solo mueve la oruga de afuera, que además arrastra a la otra.
        let inner = usize::from(steer > 0.0);
        let coasting = 1.0 - Self::clutch(steer.abs());
        let grade = motion.ground_force[0] + motion.ground_force[1] - spec.mass * motion.acceleration;
        let load = grade - motion.ground_force[inner] * coasting;
        self.grade += (grade - self.grade) * (1.0 - (-dt * 3.0).exp());
        self.resistance += (load - self.resistance) * (1.0 - (-dt * 3.0).exp());

        let top = spec.gearbox.forward.len() as i32;
        let rpm_in = |gear: i32| (track_speed / Self::gear_speed(spec, gear)).max(0.0) * spec.engine.max_rpm;
        if push == 0.0 {
            // Frenando o en rodadura: acompaña la velocidad con la marcha que corresponda.
            if self.gear > 1 && rpm_in(self.gear) < 1000.0 {
                self.gear -= 1;
            }
            return;
        }
        let wanted = push.signum() as i32;
        if self.gear.signum() != wanted {
            self.gear = wanted;
            self.shifting = if track_speed.abs() > 0.5 { spec.gearbox.shift_time } else { 0.15 };
            return;
        }
        if self.shifting > 0.0 || self.gear < 0 {
            return;
        }
        let rpm = rpm_in(self.gear);
        if self.gear < top && rpm > 2250.0 / 2600.0 * spec.engine.max_rpm && self.patience == 0.0 {
            let next = self.gear + 1;
            let available = spec.engine.full_torque(rpm_in(next).max(900.0))
                * Self::leverage(spec, next)
                * spec.gearbox.efficiency
                * push.abs();
            // Durante el cambio el motor no empuja: cuesta arriba se perdería el envión.
            let lost = (self.grade.max(0.0) / spec.mass + 0.6) * spec.gearbox.shift_time;
            let entry = (track_speed - lost) / Self::gear_speed(spec, next);
            if available > self.resistance * 1.15 && entry > 0.33 {
                self.gear = next;
                self.shifting = spec.gearbox.shift_time;
                self.patience = 0.8;
            }
        } else if self.gear > 1 && self.overloaded(spec, rpm, push) && rpm_in(self.gear - 1) < 0.95 * spec.engine.max_rpm {
            // Cuesta o curva cerrada: rebaja antes de perder el envión.
            self.gear -= 1;
            self.shifting = spec.gearbox.shift_time;
            self.patience = 1.5;
        } else if self.gear > 1 && rpm < 0.34 * spec.engine.max_rpm {
            // Si perdió mucha velocidad durante un cambio puede bajar varias marchas juntas.
            while self.gear > 1 && rpm_in(self.gear) < 0.5 * spec.engine.max_rpm {
                self.gear -= 1;
            }
            self.shifting = spec.gearbox.shift_time * 0.7;
            self.patience = 2.0;
        }
    }
}
