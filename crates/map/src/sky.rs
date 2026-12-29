//! El cielo de un mapa: hora, nubes y luna, y dónde está cada astro.
//!
//! Lugar y fecha reales, según el paisaje: Sidi Bou Zid, el día en que empezó la batalla, o Normandía, a los pocos días del
//! desembarco. Las fórmulas del sol son las de baja precisión del
//! Astronomical Almanac, con un error de centésimas de grado: el disco del sol mide medio.

use common::Pair;
use glam::{Mat3, Vec3};
use serde::{Deserialize, Serialize};

use crate::Climate;

/// Dónde y cuándo es la batalla.
struct Place {
    /// En grados.
    latitude: f64,
    longitude: f64,
    /// Día juliano, a las 0 h de Greenwich.
    day: f64,
    /// Lo que marcaba el reloj respecto de Greenwich, en horas.
    clock: f64,
}

/// Sidi Bou Zid, 14 de febrero de 1943. <https://en.wikipedia.org/wiki/Battle_of_Sidi_Bou_Zid>. La hora, de la base de datos `tz`
/// (`Africa/Tunis`).
const TUNISIA: Place = Place { latitude: 34.87, longitude: 9.48, day: 2_430_769.5, clock: 1.0 };
/// Sainte-Mère-Église, 10 de junio de 1944. <https://en.wikipedia.org/wiki/Sainte-M%C3%A8re-%C3%89glise>. Tanto la hora alemana de
/// verano (`Europe/Paris` en `tz`) como la doble hora de verano británica, que usaban los aliados, iban dos horas adelante.
const NORMANDY: Place = Place { latitude: 49.41, longitude: -1.32, day: 2_431_251.5, clock: 2.0 };

/// Alrededor de esta época está calculada la posición de las estrellas (`assets/data/stars.csv`).
const J2000: f64 = 2_451_545.0;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Sky {
    /// Hora del reloj, de 0 a 24.
    pub hour: f32,
    /// Parte del cielo tapada por las nubes, de 0 a 100.
    pub clouds: f32,
    pub moon: Moon,
    /// Decide el lugar y la fecha. No se guarda acá: es el paisaje del terreno (`Map::settle`).
    #[serde(skip)]
    pub climate: Climate,
}

impl Default for Sky {
    fn default() -> Self {
        Self { hour: 14.75, clouds: 0.0, moon: Moon::Random, climate: Climate::default() }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Moon {
    /// Una distinta en cada partida.
    #[default]
    Random,
    Full,
    New,
    FirstQuarter,
    LastQuarter,
    None,
}

impl Moon {
    pub const ALL: [Self; 6] = [Self::Random, Self::Full, Self::FirstQuarter, Self::LastQuarter, Self::New, Self::None];

    pub fn label(self) -> Pair {
        match self {
            Self::Random => ("Random", "Al azar"),
            Self::Full => ("Full", "Llena"),
            Self::New => ("New", "Nueva"),
            Self::FirstQuarter => ("First quarter", "Cuarto creciente"),
            Self::LastQuarter => ("Last quarter", "Cuarto menguante"),
            Self::None => ("No moon", "Sin luna"),
        }
    }

    /// La que toca en esta partida, según un número cualquiera.
    pub fn drawn(self, dice: u32) -> Self {
        if self == Self::Random { Self::ALL[1 + dice as usize % (Self::ALL.len() - 1)] } else { self }
    }

    /// Cuánto va detrás del sol, en grados: es lo que decide la fase.
    fn elongation(self) -> Option<f64> {
        match self {
            Self::New => Some(0.0),
            Self::FirstQuarter => Some(90.0),
            Self::Full => Some(180.0),
            Self::LastQuarter => Some(270.0),
            Self::Random | Self::None => None,
        }
    }

    /// Cuánto alumbra respecto de la llena. De verdad un cuarto da una décima parte; acá más, para que se pueda jugar. `ESTIMADO`
    pub fn glow(self) -> f32 {
        match self {
            Self::Full => 1.0,
            Self::FirstQuarter | Self::LastQuarter => 0.45,
            Self::New | Self::Random | Self::None => 0.0,
        }
    }
}

/// Inclinación del eje de la Tierra.
fn tilt(day: f64) -> f64 {
    (23.439 - 4.0e-7 * day).to_radians()
}

/// Longitud del sol sobre la eclíptica, en grados.
fn solar_longitude(day: f64) -> f64 {
    let anomaly = (357.528 + 0.985_600_3 * day).to_radians();
    280.460 + 0.985_647_4 * day + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()
}

impl Sky {
    /// Deja todo dentro de lo posible, aunque el archivo se haya escrito a mano.
    pub(crate) fn tidy(&mut self) {
        self.hour = if self.hour.is_finite() { self.hour.rem_euclid(24.0) } else { Self::default().hour };
        self.clouds = if self.clouds.is_finite() { self.clouds.clamp(0.0, 100.0) } else { 0.0 };
    }

    fn place(&self) -> Place {
        match self.climate {
            Climate::Desert => TUNISIA,
            Climate::Countryside => NORMANDY,
        }
    }

    /// Días desde el año 2000.
    fn day(&self) -> f64 {
        let Place { day, clock, .. } = self.place();
        day + (self.hour as f64 - clock) / 24.0 - J2000
    }

    /// Lleva las direcciones del catálogo de estrellas (X hacia el punto vernal, Z hacia el polo norte celeste) a las del mundo.
    pub fn celestial(&self) -> Mat3 {
        let Place { latitude, longitude, .. } = self.place();
        let turn = (280.460_618_37 + 360.985_647_366_29 * self.day() + longitude).rem_euclid(360.0).to_radians();
        let ((ts, tc), (ls, lc)) = (turn.sin_cos(), latitude.to_radians().sin_cos());
        // Este, arriba y sur de cada uno de los tres ejes.
        let axis = |east: f64, up: f64, south: f64| Vec3::new(east as f32, up as f32, south as f32);
        Mat3::from_cols(axis(-ts, lc * tc, ls * tc), axis(tc, lc * ts, ls * ts), axis(0.0, ls, -lc))
    }

    /// Dirección hacia un punto de la eclíptica.
    fn ecliptic(&self, longitude: f64) -> Vec3 {
        let ((s, c), (ts, tc)) = (longitude.to_radians().sin_cos(), tilt(self.day()).sin_cos());
        (self.celestial() * Vec3::new(c as f32, (s * tc) as f32, (s * ts) as f32)).normalize()
    }

    /// Dirección hacia el sol.
    pub fn sun(&self) -> Vec3 {
        self.ecliptic(solar_longitude(self.day()))
    }

    /// Dirección hacia la luna en esa fase: la llena sale cuando se pone el sol, la creciente está alta al atardecer. No es la que hubo
    /// ese día, que la elige quien hace el mapa.
    pub fn moon(&self, phase: Moon) -> Option<Vec3> {
        Some(self.ecliptic(solar_longitude(self.day()) + phase.elongation()?))
    }

    /// Horas a las que sale y se pone el sol, contando la refracción y el tamaño del disco.
    pub fn sunrise_and_sunset(&self) -> (f32, f32) {
        let height = |hour: f32| Self { hour, ..*self }.sun().y - (-0.833_f32).to_radians().sin();
        let cross = |mut low: f32, mut high: f32| {
            let rising = height(high) > 0.0;
            for _ in 0..24 {
                let middle = (low + high) / 2.0;
                if (height(middle) > 0.0) == rising { high = middle } else { low = middle }
            }
            high
        };
        (cross(3.0, 12.0), cross(13.0, 23.5))
    }
}

/// Altura sobre el horizonte y rumbo de una dirección, en grados.
pub fn bearing(direction: Vec3) -> (f32, f32) {
    let up = direction.y.clamp(-1.0, 1.0).asin().to_degrees();
    (up, direction.x.atan2(-direction.z).to_degrees().rem_euclid(360.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: f32) -> Sky {
        Sky { hour, ..Sky::default() }
    }

    /// Mediodía solar: 12 h, más el huso, menos 38 min de longitud y más 14 min de ecuación del tiempo en febrero.
    #[test]
    fn the_sun_crosses_the_south_at_noon_and_rises_and_sets_where_it_should() {
        let (height, heading) = bearing(at(12.0 + 1.0 - 9.48 / 15.0 + 14.2 / 60.0).sun());
        // 90 − latitud − 13,2° de declinación.
        assert!((height - 41.95).abs() < 0.3 && (heading - 180.0).abs() < 0.4, "{height}° al {heading}°");
        let (rise, set) = Sky::default().sunrise_and_sunset();
        assert!((rise - 7.20).abs() < 0.08 && (set - 18.02).abs() < 0.08, "sale {rise} y se pone {set}");
        // En invierno sale al sur del este y se pone al sur del oeste.
        assert!((104.0..108.0).contains(&bearing(at(rise).sun()).1) && (252.0..256.0).contains(&bearing(at(set).sun()).1));
        assert!(at(0.5).sun().y < -0.9, "a medianoche está bien abajo");
    }

    /// En junio, con dos horas de adelanto, el mediodía es a las 14:05 y se hace de noche tardísimo.
    #[test]
    fn june_days_in_normandy_are_long() {
        let june = |hour: f32| Sky { climate: Climate::Countryside, ..at(hour) };
        let (height, heading) = bearing(june(12.0 + 2.0 + 1.32 / 15.0 - 0.7 / 60.0).sun());
        // 90 − latitud + 23° de declinación.
        assert!((height - 63.6).abs() < 0.3 && (heading - 180.0).abs() < 0.6, "{height}° al {heading}°");
        let (rise, set) = june(0.0).sunrise_and_sunset();
        assert!((5.8..6.1).contains(&rise) && (22.0..22.2).contains(&set), "sale {rise} y se pone {set}");
    }

    #[test]
    fn the_stars_are_where_the_almanac_says() {
        let star = |ra: f32, dec: f32| {
            let ((s, c), (ds, dc)) = (ra.to_radians().sin_cos(), dec.to_radians().sin_cos());
            Vec3::new(dc * c, dc * s, ds)
        };
        for hour in [0.0, 7.0, 21.0] {
            // El polo no se mueve: está al norte, tan alto como la latitud.
            let (height, heading) = bearing(at(hour).celestial() * Vec3::Z);
            assert!((height - 34.87).abs() < 0.01 && !(0.01..359.99).contains(&heading), "{height}° al {heading}°");
        }
        // Sirio culmina al sur poco antes de las 22, y Orión está alto esa noche.
        let sirius = |hour: f32| bearing(at(hour).celestial() * star(100.65, -16.65));
        let best = (0..240).map(|i| i as f32 / 10.0).max_by(|a, b| sirius(*a).0.total_cmp(&sirius(*b).0)).unwrap();
        assert!((21.4..22.0).contains(&best) && (sirius(best).0 - 38.5).abs() < 0.2, "a las {best}: {:?}", sirius(best));
    }

    #[test]
    fn each_moon_keeps_its_own_hours() {
        let height = |hour: f32, moon: Moon| at(hour).moon(moon).unwrap().y;
        assert!(height(0.6, Moon::Full) > 0.85 && height(12.6, Moon::Full) < -0.4);
        assert!(height(18.5, Moon::FirstQuarter) > 0.8 && height(5.0, Moon::FirstQuarter) < 0.0);
        assert!(height(6.6, Moon::LastQuarter) > 0.4 && height(18.6, Moon::LastQuarter) < 0.0);
        assert!(at(15.0).moon(Moon::New).unwrap().dot(at(15.0).sun()) > 0.9999);
        assert_eq!(at(15.0).moon(Moon::None), None);
    }

    #[test]
    fn a_random_moon_can_be_any_of_them() {
        let drawn: Vec<_> = (0..5).map(|dice| Moon::Random.drawn(dice)).collect();
        assert!(Moon::ALL[1..].iter().all(|moon| drawn.contains(moon)) && !drawn.contains(&Moon::Random));
        assert_eq!(Moon::Full.drawn(3), Moon::Full);
    }
}
