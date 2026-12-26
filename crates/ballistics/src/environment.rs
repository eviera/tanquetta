use glam::DVec3;

/// Constante del aire seco, en J/(kg·K).
const AIR: f64 = 287.05;
/// Cuánto se enfría el aire al subir, en K/m.
const LAPSE: f64 = 0.0065;
/// Velocidad de giro de la Tierra, en rad/s.
const EARTH_SPIN: f64 = 7.2921e-5;

/// Aire, viento y lugar del planeta donde vuela el proyectil.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    /// A la altura Y = 0: grados Celsius y pascales.
    pub temperature: f64,
    pub pressure: f64,
    /// Hacia dónde sopla, en m/s.
    pub wind: DVec3,
    pub gravity: f64,
    /// Latitud en grados, positiva al norte. Sin latitud no se calcula el efecto de la rotación terrestre.
    pub latitude: Option<f64>,
}

impl Default for Environment {
    /// Atmósfera estándar a nivel del mar, sin viento y sin rotación terrestre.
    fn default() -> Self {
        Self { temperature: 15.0, pressure: 101_325.0, wind: DVec3::ZERO, gravity: 9.80665, latitude: None }
    }
}

impl Environment {
    /// Densidad (kg/m³) y velocidad del sonido (m/s) a una altura.
    pub fn air(&self, height: f64) -> (f64, f64) {
        let ground = self.temperature + 273.15;
        let kelvin = (ground - LAPSE * height).max(150.0);
        let pressure = self.pressure * (kelvin / ground).powf(self.gravity / (AIR * LAPSE));
        (pressure / (AIR * kelvin), (1.4 * AIR * kelvin).sqrt())
    }

    /// Eje de rotación de la Tierra en los ejes del mundo, en rad/s.
    fn spin(&self) -> DVec3 {
        let Some(latitude) = self.latitude else { return DVec3::ZERO };
        let (up, north) = latitude.to_radians().sin_cos();
        EARTH_SPIN * DVec3::new(0.0, up, -north)
    }

    /// Todo lo que acelera a un proyectil además del aire.
    pub fn free_fall(&self, velocity: DVec3) -> DVec3 {
        DVec3::NEG_Y * self.gravity - 2.0 * self.spin().cross(velocity)
    }
}
