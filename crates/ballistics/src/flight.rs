use glam::DVec3;

use crate::{Environment, Round, drag_coefficient};

/// Paso máximo de integración, en segundos. Con Runge-Kutta de cuarto orden el error es de milímetros a 2 km.
const MAX_STEP: f64 = 0.01;

/// Un proyectil en vuelo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub position: DVec3,
    pub velocity: DVec3,
    /// Segundos desde el disparo.
    pub time: f64,
    drag: f64,
}

impl Shot {
    /// Sale de la boca hacia `direction`, con la velocidad del vehículo sumada.
    pub fn fire(round: &Round, muzzle: DVec3, direction: DVec3, carrier: DVec3) -> Self {
        let velocity = direction.normalize_or(DVec3::NEG_Z) * round.muzzle_velocity + carrier;
        Self { position: muzzle, velocity, time: 0.0, drag: round.drag_area_per_mass() }
    }

    pub fn acceleration(&self, environment: &Environment, position: DVec3, velocity: DVec3) -> DVec3 {
        let (density, sound) = environment.air(position.y);
        let relative = velocity - environment.wind;
        let speed = relative.length();
        let drag = -density * self.drag * drag_coefficient(speed / sound) * speed * relative;
        drag + environment.free_fall(velocity)
    }

    /// Avanza `dt` segundos. El tramo recorrido es el segmento entre la posición anterior y la nueva.
    pub fn advance(&mut self, environment: &Environment, dt: f64) {
        let steps = (dt / MAX_STEP).ceil().max(1.0);
        for _ in 0..steps as usize {
            self.step(environment, dt / steps);
        }
    }

    fn step(&mut self, environment: &Environment, h: f64) {
        let (p, v) = (self.position, self.velocity);
        let a1 = self.acceleration(environment, p, v);
        let v2 = v + a1 * (h / 2.0);
        let a2 = self.acceleration(environment, p + v * (h / 2.0), v2);
        let v3 = v + a2 * (h / 2.0);
        let a3 = self.acceleration(environment, p + v2 * (h / 2.0), v3);
        let v4 = v + a3 * h;
        let a4 = self.acceleration(environment, p + v3 * h, v4);
        self.position = p + (v + 2.0 * v2 + 2.0 * v3 + v4) * (h / 6.0);
        self.velocity = v + (a1 + 2.0 * a2 + 2.0 * a3 + a4) * (h / 6.0);
        self.time += h;
    }

    /// Vuela hasta alejarse `range` metros en horizontal del punto de partida. `None` si cae antes de llegar.
    pub fn at_range(mut self, environment: &Environment, range: f64) -> Option<Self> {
        let start = self.position;
        let distance = |shot: &Self| (shot.position - start).with_y(0.0).length();
        while distance(&self) < range {
            let before = self;
            self.step(environment, MAX_STEP);
            let (near, far) = (distance(&before), distance(&self));
            if far >= range {
                // Afina dentro del último paso; la velocidad cambia poco en una centésima de segundo.
                let mut fraction = (range - near) / (far - near);
                for _ in 0..3 {
                    self = before;
                    self.step(environment, MAX_STEP * fraction);
                    let slope = self.velocity.with_y(0.0).length() * MAX_STEP;
                    fraction += (range - distance(&self)) / slope;
                }
                return Some(self);
            }
            if far - near < 0.05 || self.time > 60.0 {
                return None;
            }
        }
        Some(self)
    }
}

/// Desvía una dirección según la dispersión del arma (milirradianes). `normal` son dos valores de una distribución
/// normal estándar: el azar lo pone quien llama, para que los tests y las repeticiones sean exactos.
pub fn scatter(direction: DVec3, dispersion: f64, normal: [f64; 2]) -> DVec3 {
    let forward = direction.normalize_or(DVec3::NEG_Z);
    let (side, up) = forward.any_orthonormal_pair();
    (forward + (side * normal[0] + up * normal[1]) * dispersion * 1e-3).normalize()
}
