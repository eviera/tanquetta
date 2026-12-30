use common::Pair;
use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::{
    noise::{fbm, hash, ridged, value},
    town::{Layout, Roads, Town},
};

/// Qué paisaje es.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Climate {
    /// El norte de África: arena, piedras y chumberas.
    #[default]
    Desert,
    /// Campo verde de Europa: parcelas, setos y árboles.
    Countryside,
}

impl Climate {
    pub const ALL: [Self; 2] = [Self::Desert, Self::Countryside];

    pub fn label(self) -> Pair {
        match self {
            Self::Desert => ("Desert", "Desierto"),
            Self::Countryside => ("Green countryside", "Campo verde"),
        }
    }

    fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

/// Receta del terreno: con los mismos números sale siempre el mismo desierto.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Land {
    /// Cambia todo el dibujo del relieve.
    pub seed: u32,
    #[serde(skip_serializing_if = "Climate::is_usual")]
    pub climate: Climate,
    /// Multiplicadores; con 1 queda como en la demo. Ondulaciones de la llanura, cauces secos y altura de las montañas.
    pub waves: f32,
    pub wadis: f32,
    pub mountains: f32,
    /// Cantidad de rocas y de plantas.
    pub rocks: f32,
    pub plants: f32,
    pub ranges: Vec<Range>,
    pub djebels: Vec<Djebel>,
    pub summits: Vec<Summit>,
    /// El pueblo, si hay uno.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub town: Option<Town>,
}

/// Cordillera que cierra el mapa por un lado.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Range {
    /// Hacia dónde queda, en grados desde el norte.
    pub bearing: f32,
    /// A qué distancia del centro empieza a subir y altura de sus crestas, en metros.
    pub distance: f32,
    pub height: f32,
}

/// Cerro aislado.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Djebel {
    pub at: (f32, f32),
    pub radius: f32,
    pub height: f32,
    /// Giro, en grados: visto desde arriba es más largo que ancho.
    pub turn: f32,
}

/// Cima emparejada para que entre un tanque.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Summit {
    pub at: (f32, f32),
    /// Metros que sube o baja respecto de la altura que tendría ese punto.
    pub lift: f32,
}

impl Default for Land {
    fn default() -> Self {
        Self {
            seed: 0,
            climate: Climate::default(),
            waves: 1.0,
            wadis: 1.0,
            mountains: 1.0,
            rocks: 1.0,
            plants: 1.0,
            ranges: Vec::new(),
            djebels: Vec::new(),
            summits: Vec::new(),
            town: None,
        }
    }
}

/// Cuántos cerros puede haber.
const MOST_DJEBELS: usize = 6;

impl Land {
    /// Cambia el dibujo del terreno: reparte de nuevo cordilleras y cerros. Los multiplicadores quedan como estaban.
    pub fn reseed(&mut self, seed: u32) {
        let roll = |what: i32| hash(what, 0, seed.wrapping_add(0x51));
        self.seed = seed;
        let count = match roll(0) {
            chance if chance < 0.12 => 0,
            chance if chance < 0.80 => 1,
            _ => 2,
        };
        let first = 360.0 * roll(1);
        self.ranges = (0..count)
            .map(|i| Range {
                bearing: (first + 180.0 * i as f32 + 70.0 * (roll(10 + i) - 0.5)).rem_euclid(360.0).round(),
                distance: (480.0 + 380.0 * roll(20 + i)).round(),
                height: (260.0 + 190.0 * roll(30 + i)).round(),
            })
            .collect();
        self.set_djebels((roll(2) * 4.0) as usize);
    }

    /// Pone esta cantidad de cerros. Siempre salen en el mismo orden, así que agregar uno no mueve los anteriores.
    pub fn set_djebels(&mut self, count: usize) {
        self.djebels.clear();
        self.summits.clear();
        for attempt in 0..200 {
            if self.djebels.len() == count.min(MOST_DJEBELS) {
                break;
            }
            let roll = |what: i32| hash(what, attempt, self.seed.wrapping_add(0xD1E));
            // Lejos del centro, para que quede llanura donde pelear, y sin salirse del mapa.
            let at = Vec2::from_angle(std::f32::consts::TAU * roll(0)) * (430.0 + 420.0 * roll(1));
            let radius = 210.0 + 190.0 * roll(2);
            let apart = |other: &Djebel| Vec2::from(other.at).distance(at) > 0.75 * (radius + other.radius);
            if at.abs().max_element() < 760.0 && self.djebels.iter().all(apart) {
                self.djebels.push(Djebel {
                    at: at.round().into(),
                    radius: radius.round(),
                    height: (70.0 + 90.0 * roll(3)).round(),
                    turn: (180.0 * roll(4)).round(),
                });
            }
        }
        self.flatten_summits();
    }

    /// Empareja la parte más alta de cada cerro.
    fn flatten_summits(&mut self) {
        let shape = Shape::new(Self { mountains: 1.0, town: None, ..self.clone() });
        let summits = self.djebels.iter().map(|djebel| {
            let center = Vec2::from(djebel.at);
            let mut peak = (f32::MIN, center);
            for step in [16.0, 3.0] {
                let middle = peak.1;
                for i in -12..=12 {
                    for j in -12..=12 {
                        let at = middle + Vec2::new(i as f32, j as f32) * step;
                        let height = shape.at(at.x, at.y);
                        if at.distance(center) < 0.6 * djebel.radius && height > peak.0 {
                            peak = (height, at);
                        }
                    }
                }
            }
            Summit { at: peak.1.round().into(), lift: -3.0 }
        });
        self.summits = summits.collect();
    }
}

/// Altura del suelo en cualquier punto, calculada directo de la receta.
#[derive(Clone, Debug)]
pub struct Shape {
    land: Land,
    /// Altura de cada cima emparejada.
    levels: Vec<f32>,
    site: Option<Site>,
    roads: Roads,
}

/// El suelo de un pueblo: casi plano, con la inclinación que ya tenía el terreno.
#[derive(Clone, Copy, Debug)]
struct Site {
    center: Vec2,
    turn: Vec2,
    extent: Vec2,
    level: f32,
    slope: Vec2,
}

/// Cuánto se puede inclinar el suelo de un pueblo, como tangente.
const GENTLE: f32 = 0.022;

impl Site {
    fn new(town: &Town, natural: impl Fn(f32, f32) -> f32) -> Self {
        let (center, turn, extent) = (town.center(), Vec2::from_angle(town.turn.to_radians()), Layout::extent(town));
        // El plano que mejor sigue al terreno que había.
        let (mut total, mut lean, mut spread) = (0.0, Vec2::ZERO, Vec2::ZERO);
        const HALF: i32 = 4;
        for i in -HALF..=HALF {
            for j in -HALF..=HALF {
                let way = Vec2::new(i as f32, j as f32) / HALF as f32 * extent.max_element();
                let height = natural(center.x + way.x, center.y + way.y);
                total += height;
                lean += way * height;
                spread += way * way;
            }
        }
        let slope = (lean / spread).clamp_length_max(GENTLE);
        Self { center, turn, extent, level: total / ((2 * HALF + 1) * (2 * HALF + 1)) as f32, slope }
    }

    /// Altura que pide en un punto, y cuánto manda ahí, de 0 a 1.
    fn at(&self, at: Vec2, natural: f32) -> (f32, f32) {
        let away = at - self.center;
        let outside = (Vec2::new(self.turn.x, -self.turn.y).rotate(away).abs() - self.extent).max(Vec2::ZERO).length();
        let plane = self.level + self.slope.dot(away);
        // Queda apenas una insinuación de las lomas.
        (plane + (0.22 * (natural - plane)).clamp(-1.2, 1.2), 1.0 - smoothstep(26.0, 170.0, outside))
    }
}

impl Shape {
    pub fn new(land: Land) -> Self {
        let mut shape = Self { land, levels: Vec::new(), site: None, roads: Roads::default() };
        shape.levels = shape.land.summits.iter().map(|summit| shape.natural(summit.at.0, summit.at.1) + summit.lift).collect();
        shape.site = shape.land.town.map(|town| Site::new(&town, |x, z| shape.natural(x, z)));
        // Las carreteras se trazan sobre el terreno con el pueblo ya puesto.
        shape.roads = shape.land.town.map(|town| Roads::new(&town, |at| shape.at(at.x, at.y))).unwrap_or_default();
        shape
    }

    pub fn land(&self) -> &Land {
        &self.land
    }

    /// Las carreteras que llegan al pueblo.
    pub fn roads(&self) -> &Roads {
        &self.roads
    }

    pub fn at(&self, x: f32, z: f32) -> f32 {
        let mut ground = self.natural(x, z);
        for (summit, level) in self.land.summits.iter().zip(&self.levels) {
            // Se inclina un poco hacia el centro del mapa: si fuera horizontal, desde abajo el borde taparía al tanque.
            let summit = Vec2::from(summit.at);
            let away = Vec2::new(x, z) - summit;
            let flat = 1.0 - smoothstep(13.0, 34.0, away.length());
            if flat > 0.0 {
                let level = level + 0.15 * away.dot(summit.normalize_or_zero());
                ground += (level - ground) * flat;
            }
        }
        if let Some(site) = &self.site {
            let (level, weight) = site.at(Vec2::new(x, z), ground);
            ground += (level - ground) * weight;
        }
        if let Some((level, weight)) = self.roads.level(Vec2::new(x, z)) {
            ground += (level - ground) * weight;
        }
        ground
    }

    /// Forma del desierto, inspirada en la llanura de Sidi Bou Zid y sus djebels: ruido fractal para la llanura, crestas
    /// («ridged multifractal») para las montañas, y las coordenadas deformadas para que nada quede derecho.
    fn natural(&self, x: f32, z: f32) -> f32 {
        let land = &self.land;
        let noise = |base: u32| base.wrapping_add(land.seed.wrapping_mul(1009));
        let warp = |x: f32, z: f32| {
            let shift = |seed: u32| 60.0 * fbm(x / 210.0, z / 210.0, 2, noise(seed));
            (x + shift(900), z + shift(950))
        };
        let (wx, wz) = warp(x, z);
        let plain = land.waves * 11.0 * fbm(wx / 480.0, wz / 480.0, 3, noise(10));
        let hummocks = land.waves * 1.7 * fbm(wx / 62.0, wz / 62.0, 3, noise(20));
        // Relieve fino, apenas insinuado: el tanque copia cada ondulación y con más altura cabecea sin parar.
        let bumps = 0.10 * fbm(x / 13.0, z / 13.0, 2, noise(30));

        // Lechos secos: siguen la línea media de un ruido amplio.
        let line = (value(wx / 430.0 + 3.7, wz / 430.0, noise(40)) - 0.5).abs();
        let wadi = land.wadis * -3.2 * (1.0 - smoothstep(0.004, 0.050, line));

        let mut mountain = 0.0f32;
        for (i, range) in land.ranges.iter().enumerate() {
            let salt = 17 * i as u32;
            let (sin, cos) = range.bearing.to_radians().sin_cos();
            let (along, across) = (x * sin - z * cos, x * cos + z * sin);
            let rise = along + 260.0 * fbm(across / 700.0, 0.3, 2, noise(50 + salt));
            let rise = smoothstep(range.distance, range.distance + 1840.0, rise);
            let ridges = 30.0 / 390.0 + 360.0 / 390.0 * ridged(wx / 1500.0, wz / 1500.0, 7, noise(60 + salt));
            mountain = mountain.max(land.mountains * rise * range.height * ridges);
        }
        // Lomas lejanas en el resto del horizonte.
        let away = smoothstep(1300.0, 5200.0, Vec2::new(x, z).length());
        mountain = mountain.max(away * 260.0 * ridged(x / 2900.0, z / 2900.0, 6, noise(80)));
        for (i, djebel) in land.djebels.iter().enumerate() {
            let (dx, dz) = (x - djebel.at.0, z - djebel.at.1);
            let (sin, cos) = djebel.turn.to_radians().sin_cos();
            let spread = Vec2::new(dx * cos + dz * sin, (dz * cos - dx * sin) * 1.3).length();
            if spread < djebel.radius {
                let slope = 1.0 - smoothstep(djebel.radius * 50.0 / 370.0, djebel.radius, spread);
                let (rx, rz) = warp(dx + 600.0, dz - 610.0);
                let ridges = 45.0 / 140.0 + 95.0 / 140.0 * ridged(rx / 330.0, rz / 330.0, 5, noise(70 + 23 * i as u32));
                mountain += land.mountains * slope * djebel.height * ridges;
            }
        }

        let flatness = 1.0 - smoothstep(4.0, 40.0, mountain) * 0.7;
        plain + (hummocks + wadi) * flatness + bumps + mountain
    }
}

pub fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
