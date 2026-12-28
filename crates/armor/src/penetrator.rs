use ballistics::{Environment, Kind, Round, Shot};
use glam::DVec3;

/// Exponente de De Marre: cómo crece la perforación con la velocidad.
const DE_MARRE: f64 = 1.43;
/// Cuánto castiga la inclinación: el espesor equivale a espesor / cos(ángulo)^1,43.
const SLOPE: f64 = 1.43;
/// Ángulo de impacto de las tablas históricas, en grados desde la perpendicular.
const TABLE_ANGLE: f64 = 30.0;
/// Lo mismo para una flecha: lo que importa es su largo, y la velocidad cuenta menos que en una bala. ESTIMADO.
const DART: f64 = 1.0;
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
        // Las tablas de las flechas y las cargas huecas ya miden el espesor sobre el camino del proyectil.
        let table = if eats_through(round.kind) { 1.0 } else { slope_factor(TABLE_ANGLE.to_radians()) };
        let reference = match round.penetration.first() {
            Some(&(range, thickness)) => {
                let shot = Shot::fire(round, DVec3::ZERO, DVec3::NEG_Z, DVec3::ZERO).at_range(&Environment::default(), range);
                let speed = shot.map_or(round.muzzle_velocity, |shot| shot.velocity.length());
                (speed, thickness * table)
            }
            None => (round.muzzle_velocity, BLUNT * round.caliber),
        };
        Self { kind: round.kind, mass: round.mass, caliber: round.caliber, explosive: round.explosive, reference }
    }

    /// Milímetros que perfora de frente a una velocidad.
    pub fn capacity(&self, speed: f64) -> f64 {
        let growth = match self.kind {
            Kind::ShapedCharge => return self.reference.1,
            Kind::Dart => DART,
            _ => DE_MARRE,
        };
        self.reference.1 * (speed / self.reference.0).max(0.0).powf(growth)
    }

    /// Cuánto más gruesa le parece una chapa inclinada.
    pub(crate) fn slope(&self, angle: f64) -> f64 {
        if eats_through(self.kind) { 1.0 / angle.cos().max(0.05) } else { slope_factor(angle) }
    }

    /// Atraviesa un espesor de frente, si puede. `speed` es la velocidad con la que sigue, y `left`, la parte que queda de la flecha o del
    /// chorro, de 0 a 1.
    pub(crate) fn pass(&self, thickness: f64, speed: &mut f64, left: &mut f64) -> bool {
        if eats_through(self.kind) {
            // Se van gastando: los milímetros que pasaron no están más, y lo que queda sigue a la misma velocidad.
            *left -= thickness / self.capacity(*speed).max(1.0);
            return *left > 0.0;
        }
        let limit = self.reference.0 * (thickness / self.reference.1).powf(1.0 / DE_MARRE);
        if *speed <= limit {
            return false;
        }
        // Lo que gasta en una chapa le falta en la siguiente.
        *speed = (*speed * *speed - limit * limit).sqrt();
        true
    }

    /// Desde qué ángulo empieza a rebotar y cuántos grados después rebota siempre.
    pub(crate) fn bounce(&self) -> (f64, f64) {
        // Una flecha solo resbala casi paralela a la chapa. ESTIMADO.
        if self.kind == Kind::Dart { (80.0, 6.0) } else { (58.0, 17.0) }
    }

    pub fn energy(&self, speed: f64) -> f64 {
        0.5 * self.mass * speed * speed
    }
}

/// Las que perforan consumiéndose, y no de un golpe.
fn eats_through(kind: Kind) -> bool {
    matches!(kind, Kind::Dart | Kind::ShapedCharge)
}

/// Cuánto más gruesa le parece a una bala una chapa inclinada. `angle` en radianes desde la perpendicular.
fn slope_factor(angle: f64) -> f64 {
    angle.cos().max(0.05).powf(-SLOPE)
}
