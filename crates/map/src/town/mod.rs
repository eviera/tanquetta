//! El pueblo: calles, plaza, casas, tapias y lo que hay en la calle. Se calcula entero a partir de una receta corta, igual que el
//! relieve, así el juego, el editor, el minimapa, el radar y los enemigos hablan siempre de las mismas casas.
//!
//! Es un pueblo francés inventado, como los de Normandía antes de la guerra: calles torcidas de barro, una principal asfaltada que
//! llega de afuera, la plaza con la iglesia, negocios alrededor, casas pegadas en el centro y sueltas, con galpones, en las afueras. Cada
//! tanto hay una manzana verde, sin nada.

mod building;
mod field;
mod plan;
mod roads;

use glam::Vec2;
use serde::{Deserialize, Serialize};

pub use building::{Building, Cover, Footprint, Masonry, Purpose, Roof, Trade};
use field::Field;
pub use field::{FOUNTAIN, Look, Spot};
pub use roads::Roads;

/// Receta de un pueblo: con los mismos números salen siempre las mismas casas.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Town {
    /// Dónde está el centro.
    pub at: (f32, f32),
    pub seed: u32,
    /// Giro de todo el pueblo, en grados.
    pub turn: f32,
    /// Calles en un sentido y en el otro.
    pub streets: (u32, u32),
    /// Cuánto se tuercen las calles: con 0 es una cuadrícula y con 1, un pueblo viejo.
    pub winding: f32,
}

impl Default for Town {
    fn default() -> Self {
        Self { at: (0.0, 0.0), seed: 0, turn: 0.0, streets: (13, 16), winding: 0.7 }
    }
}

impl Town {
    /// Entre cuántas calles se puede elegir en cada sentido.
    pub const STREETS: std::ops::RangeInclusive<u32> = 2..=18;
    /// Lo que tiene que quedar libre entre las últimas casas y el borde del mapa, en metros.
    const OUTSKIRTS: f32 = 90.0;

    /// Lo más lejos del centro del mapa que puede quedar, en cada eje: tiene que entrar entero.
    pub fn edge(&self) -> f32 {
        (crate::SIZE / 2.0 - plan::span(self) - Self::OUTSKIRTS).max(0.0).floor()
    }

    /// Deja todo dentro de lo posible, aunque el archivo se haya escrito a mano.
    pub fn tidy(&mut self) {
        let limit = |value: f32, edge: f32, usual: f32| if value.is_finite() { value.clamp(-edge, edge) } else { usual };
        self.turn = limit(self.turn, 3600.0, 0.0).rem_euclid(360.0);
        self.winding = limit(self.winding, 1.0, 0.7).max(0.0);
        let count = |streets: u32| streets.clamp(*Self::STREETS.start(), *Self::STREETS.end());
        self.streets = (count(self.streets.0), count(self.streets.1));
        let edge = self.edge();
        self.at = (limit(self.at.0, edge, 0.0), limit(self.at.1, edge, 0.0));
    }

    pub fn center(&self) -> Vec2 {
        self.at.into()
    }

    /// Mitad de los lados del rectángulo que ocupa con las casas de las afueras, sin girar.
    pub fn half(&self) -> Vec2 {
        plan::extent(self) + 34.0
    }
}

/// Una calle, por su línea media.
#[derive(Clone, Debug)]
pub struct Street {
    pub points: Vec<Vec2>,
    /// Ancho de la calzada, en metros.
    pub width: f32,
    /// Asfaltada. Las demás son de barro.
    pub paved: bool,
}

/// Una manzana entera sin construir: pasto y barro mezclados.
#[derive(Clone, Copy, Debug)]
pub struct Green {
    pub corners: [Vec2; 4],
    /// Cuánto barro tiene, de 0 a 1.
    pub mud: f32,
}

/// Una tapia de piedra.
#[derive(Clone, Copy, Debug)]
pub struct Fence {
    pub from: Vec2,
    pub to: Vec2,
    pub height: f32,
}

impl Fence {
    /// Espesor, en metros.
    pub const THICK: f32 = 0.42;

    pub fn footprint(&self) -> Footprint {
        let way = self.to - self.from;
        let along = way.normalize_or(Vec2::X);
        Footprint { at: (self.from + self.to) / 2.0, half: Vec2::new(way.length() / 2.0, Self::THICK / 2.0), along }
    }
}

/// Lo que hay en la calle y en los patios.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Lamp,
    Tree,
    Barrel,
    Crate,
    Bench,
    /// Mesa con sillas, en la vereda de un café.
    Table,
    /// La fuente de la plaza: es de piedra y frena a un tanque.
    Fountain,
    /// Parva de heno.
    Hay,
}

#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub thing: Thing,
    pub at: Vec2,
    /// Hacia dónde mira, como dirección.
    pub front: Vec2,
    pub size: f32,
    /// Para que no sean todos iguales.
    pub seed: u32,
}

/// El pueblo terminado, en metros del mundo.
pub struct Layout {
    pub town: Town,
    pub streets: Vec<Street>,
    /// Las cuatro esquinas de la plaza.
    pub square: [Vec2; 4],
    /// Las manzanas verdes.
    pub greens: Vec<Green>,
    pub buildings: Vec<Building>,
    pub fences: Vec<Fence>,
    pub props: Vec<Prop>,
    field: Field,
}

impl Layout {
    /// En un terreno plano.
    pub fn new(town: Town) -> Self {
        Self::on(town, &Roads::new(&town, |_| 0.0))
    }

    /// Con las carreteras que le tocan en su terreno.
    pub fn on(town: Town, roads: &Roads) -> Self {
        plan::draw(town, roads)
    }

    /// Si un punto cae en una manzana verde, cuánto barro hay ahí, de 0 a 1.
    pub fn green(&self, at: Vec2) -> Option<f32> {
        let green = self.greens.iter().find(|green| plan::within(&green.corners, at, 0.0))?;
        Some(crate::smoothstep(-0.10, 0.10, green.mud - 0.5 - 0.62 * crate::noise::fbm(at.x / 17.0, at.y / 17.0, 3, 505)))
    }

    /// Mitad de los lados del rectángulo que ocupa, girado con el pueblo.
    pub(crate) fn extent(town: &Town) -> Vec2 {
        plan::extent(town)
    }

    /// Si un punto está entre las casas, y no en las afueras.
    pub fn inside(&self, at: Vec2, margin: f32) -> bool {
        let local = Vec2::from_angle(-self.town.turn.to_radians()).rotate(at - self.town.center());
        (local.abs() - Self::extent(&self.town)).max_element() < margin
    }

    /// Todo lo que frena a un tanque y tapa la vista, con su altura.
    pub fn solids(&self) -> impl Iterator<Item = (Footprint, f32)> + '_ {
        let houses = self.buildings.iter().map(|house| (house.footprint(), house.ridge()));
        houses.chain(self.fences.iter().map(|fence| (fence.footprint(), fence.height)))
    }
}

/// Números al azar que se repiten con la misma semilla.
pub(crate) struct Chance {
    seed: u32,
    turn: i32,
}

impl Chance {
    pub fn new(seed: u32) -> Self {
        Self { seed, turn: 0 }
    }

    /// Entre 0 y 1.
    pub fn roll(&mut self) -> f32 {
        self.turn += 1;
        crate::noise::hash(self.turn, 77, self.seed)
    }

    pub fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll()
    }

    pub fn likely(&mut self, chance: f32) -> bool {
        self.roll() < chance
    }

    pub fn pick<T: Copy>(&mut self, options: &[T]) -> T {
        options[((self.roll() * options.len() as f32) as usize).min(options.len() - 1)]
    }

    pub fn seed(&mut self) -> u32 {
        (self.roll() * 1.0e6) as u32
    }
}

#[cfg(test)]
mod tests;
