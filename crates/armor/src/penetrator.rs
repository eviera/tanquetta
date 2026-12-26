use ballistics::{Environment, Kind, Round, Shot};
use glam::DVec3;

/// Exponente de De Marre: cómo crece la perforación con la velocidad.
const DE_MARRE: f64 = 1.43;
/// Cuánto castiga la inclinación: el espesor equivale a espesor / cos(ángulo)^1,43.
const SLOPE: f64 = 1.43;
/// Ángulo de impacto de las tablas históricas, en grados desde la perpendicular.
const TABLE_ANGLE: f64 = 30.0;
/// Perforación de una bala sin dato publicado (la explosiva), en milímetros por metro de calibre. ESTIMADO.
const BLUNT: f64 = 250.0;

/// Lo que un proyectil puede hacerle a una chapa.
#[derive(Clone, Copy, Debug)]
pub struct Penetrator {
    pub kind: Kind,
    pub mass: f64,
    pub caliber: f64,
    /// Gramos de explosivo.
    pub explosive: f64,
    /// (velocidad en m/s, milímetros que perfora de frente a esa velocidad)
    reference: (f64, f64),
}

impl Penetrator {
    /// Usa el primer punto de la perforación publicada y la velocidad que la bala tiene a esa distancia.
    pub fn new(round: &Round) -> Self {
        let reference = match round.penetration.first() {
            Some(&(range, thickness)) => {
                let shot = Shot::fire(round, DVec3::ZERO, DVec3::NEG_Z, DVec3::ZERO).at_range(&Environment::default(), range);
                let speed = shot.map_or(round.muzzle_velocity, |shot| shot.velocity.length());
                (speed, thickness * slope_factor(TABLE_ANGLE.to_radians()))
            }
            None => (round.muzzle_velocity, BLUNT * round.caliber),
        };
        Self { kind: round.kind, mass: round.mass, caliber: round.caliber, explosive: round.explosive, reference }
    }

    /// Milímetros que perfora de frente a una velocidad.
    pub fn capacity(&self, speed: f64) -> f64 {
        self.reference.1 * (speed / self.reference.0).max(0.0).powf(DE_MARRE)
    }

    /// Velocidad mínima para atravesar un espesor de frente.
    pub(crate) fn limit(&self, thickness: f64) -> f64 {
        self.reference.0 * (thickness / self.reference.1).powf(1.0 / DE_MARRE)
    }

    pub fn energy(&self, speed: f64) -> f64 {
        0.5 * self.mass * speed * speed
    }
}

/// Cuánto más gruesa parece una chapa inclinada. `angle` en radianes desde la perpendicular.
pub(crate) fn slope_factor(angle: f64) -> f64 {
    angle.cos().max(0.05).powf(-SLOPE)
}
