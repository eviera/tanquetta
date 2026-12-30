//! El pueblo como una grilla de un metro: cuánto lugar hay en cada punto y a qué distancia está cada calle. De acá salen los caminos de
//! los enemigos, el barro y el asfalto que se dibujan en el suelo, y los colores del mapa.

use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap},
};

use glam::Vec2;

use super::{Building, Fence, Layout, Prop, Street, Thing, Town, plan, roads::Roads};
use crate::smoothstep;

/// Metros entre casilleros.
const CELL: f32 = 1.0;
/// Hasta qué distancia se mide, en metros. Más lejos da lo mismo.
const FAR: f32 = 12.0;
/// Lo que abarca alrededor de las calles.
const MARGIN: f32 = 96.0;
/// Casilleros que se avanzan de a un paso al buscar un camino.
const PACE: i32 = 2;

/// Distancias en metros; adentro son negativas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    /// Hasta la pared más cercana.
    pub room: f32,
    /// Hasta el borde de la calle de barro, la asfaltada y la plaza.
    pub mud: f32,
    pub paved: f32,
    pub square: f32,
}

impl Spot {
    const NOWHERE: Self = Self { room: FAR, mud: FAR, paved: FAR, square: FAR };

    fn mix(self, other: Self, t: f32) -> Self {
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        Self {
            room: lerp(self.room, other.room),
            mud: lerp(self.mud, other.mud),
            paved: lerp(self.paved, other.paved),
            square: lerp(self.square, other.square),
        }
    }
}

/// Qué hay en un punto, visto desde arriba.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look<'a> {
    /// Un techo, y de qué lado está: hacia dónde cae el agua ahí.
    Roof(&'a Building, Vec2),
    Fence,
    Paved,
    Square,
    Mud,
    /// Una manzana verde, y cuánto barro hay en ese punto, de 0 a 1.
    Green(f32),
    /// Patio o jardín, de 0 a 1 según lo pisado que esté.
    Yard(f32),
}

impl PartialEq for Building {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at && self.seed == other.seed
    }
}

pub struct Field {
    /// Esquina de menor X y menor Z.
    corner: Vec2,
    /// Casilleros por lado.
    pub side: usize,
    pub spots: Vec<Spot>,
    /// Qué casas y tapias tocan cada cuadro de 8 m.
    near: HashMap<(i32, i32), Vec<u16>>,
}

/// Lado de los cuadros en los que se agrupan las casas para encontrarlas rápido.
const PATCH: f32 = 8.0;

impl Field {
    pub fn new(
        town: &Town,
        streets: &[Street],
        roads: &Roads,
        square: &[Vec2; 4],
        buildings: &[Building],
        fences: &[Fence],
    ) -> Self {
        let half = (plan::span(town) + MARGIN).ceil();
        let side = (2.0 * half / CELL) as usize + 1;
        let corner = town.center() - half;
        let mut spots = vec![Spot::NOWHERE; side * side];
        let column = |x: f32| (((x - corner.x) / CELL).max(0.0) as usize).min(side - 1);
        let row = |z: f32| (((z - corner.y) / CELL).max(0.0) as usize).min(side - 1);
        // Cada cosa se mide solo en los casilleros que tiene cerca.
        let mut stamp = |low: Vec2, high: Vec2, measure: &dyn Fn(Vec2, &mut Spot)| {
            if (high + FAR - corner).min_element() < 0.0 || (low - FAR - corner).max_element() > 2.0 * half {
                return;
            }
            for j in row(low.y - FAR)..=row(high.y + FAR) {
                for i in column(low.x - FAR)..=column(high.x + FAR) {
                    measure(corner + Vec2::new(i as f32, j as f32) * CELL, &mut spots[j * side + i]);
                }
            }
        };
        let mut near: HashMap<(i32, i32), Vec<u16>> = HashMap::new();
        let shapes = buildings.iter().map(Building::footprint).chain(fences.iter().map(Fence::footprint));
        for (index, shape) in shapes.enumerate() {
            let corners = shape.corners();
            let low = corners.into_iter().reduce(Vec2::min).unwrap_or_default();
            let high = corners.into_iter().reduce(Vec2::max).unwrap_or_default();
            stamp(low, high, &|at, spot| spot.room = spot.room.min(shape.distance(at)));
            let (a, b) = ((low / PATCH).floor().as_ivec2(), (high / PATCH).floor().as_ivec2());
            for cell in (a.x..=b.x).flat_map(|x| (a.y..=b.y).map(move |y| (x, y))) {
                near.entry(cell).or_default().push(index as u16);
            }
        }
        for street in streets {
            for pair in street.points.windows(2) {
                stamp(pair[0].min(pair[1]) - street.width, pair[0].max(pair[1]) + street.width, &|at, spot| {
                    let away = plan::distance(pair, at) - street.width / 2.0;
                    let value = if street.paved { &mut spot.paved } else { &mut spot.mud };
                    *value = value.min(away);
                });
            }
        }
        for pair in roads.lines().iter().flat_map(|line| line.windows(2)) {
            stamp(pair[0].min(pair[1]) - plan::MAIN, pair[0].max(pair[1]) + plan::MAIN, &|at, spot| {
                spot.paved = spot.paved.min(plan::distance(pair, at) - plan::MAIN / 2.0);
            });
        }
        let center = square.iter().sum::<Vec2>() / 4.0;
        let reach = square.iter().map(|corner| corner.distance(center)).fold(0.0, f32::max);
        stamp(center - reach, center + reach, &|at, spot| {
            let side = |i: usize| {
                let (a, b) = (square[i], square[(i + 1) % 4]);
                (b - a).normalize_or(Vec2::X).perp_dot(at - a)
            };
            let sides: [f32; 4] = std::array::from_fn(side);
            let around = (0..4).fold(0.0, |area, i| area + square[i].perp_dot(square[(i + 1) % 4]));
            let inside = sides.iter().map(|d| d * f32::signum(around)).fold(f32::INFINITY, f32::min);
            spot.square = -inside + 4.6;
        });
        Self { corner, side, spots, near }
    }

    /// Suma lo que además de las casas frena a un tanque.
    pub fn with_props(mut self, props: &[Prop]) -> Self {
        for prop in props.iter().filter(|prop| prop.thing == Thing::Fountain) {
            for (index, spot) in self.spots.iter_mut().enumerate() {
                let at = self.corner + Vec2::new((index % self.side) as f32, (index / self.side) as f32) * CELL;
                spot.room = spot.room.min(at.distance(prop.at) - FOUNTAIN);
            }
        }
        self
    }

    /// Lo que se mide en un punto, interpolado. Fuera de la grilla no hay nada cerca.
    pub fn spot(&self, at: Vec2) -> Spot {
        let grid = (at - self.corner) / CELL;
        let last = (self.side - 1) as f32;
        if grid.min_element() < 0.0 || grid.max_element() >= last {
            return Spot::NOWHERE;
        }
        let (col, row) = (grid.x as usize, grid.y as usize);
        let (u, v) = (grid.x.fract(), grid.y.fract());
        let sample = |i: usize, j: usize| self.spots[(row + j) * self.side + col + i];
        sample(0, 0).mix(sample(1, 0), u).mix(sample(0, 1).mix(sample(1, 1), u), v)
    }

    pub fn room(&self, at: Vec2) -> f32 {
        self.spot(at).room
    }

    /// Distancia hasta el borde de la calle más cercana.
    pub fn off_street(&self, at: Vec2) -> f32 {
        let spot = self.spot(at);
        spot.mud.min(spot.paved)
    }

    fn covers(&self, at: Vec2) -> bool {
        let grid = (at - self.corner) / CELL;
        grid.min_element() >= 0.0 && grid.max_element() < (self.side - 1) as f32
    }
}

/// Radio de la fuente de la plaza, en metros.
pub const FOUNTAIN: f32 = 2.6;

/// Un casillero por explorar, con lo que costaría pasar por él.
#[derive(PartialEq)]
struct Open {
    cost: f32,
    cell: (i32, i32),
}
impl Eq for Open {}
impl Ord for Open {
    /// Al revés: el montículo saca primero el más grande.
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.total_cmp(&self.cost).then_with(|| self.cell.cmp(&other.cell))
    }
}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Layout {
    /// Lo que hay en el suelo de un punto.
    pub fn spot(&self, at: Vec2) -> Spot {
        self.field.spot(at)
    }

    /// La grilla entera, para dibujar las calles: esquina, casilleros por lado y qué hay en cada uno.
    pub fn grid(&self) -> (Vec2, usize, &[Spot]) {
        (self.field.corner, self.field.side, &self.field.spots)
    }

    /// Metros libres alrededor de un punto. Adentro de una casa es negativo.
    pub fn room(&self, at: Vec2) -> f32 {
        self.field.room(at)
    }

    /// Si está en la zona del pueblo, donde hay que moverse por las calles.
    pub fn covers(&self, at: Vec2) -> bool {
        self.field.covers(at)
    }

    /// Si se puede ir derecho dejando `berth` metros a cada lado.
    pub fn clear(&self, from: Vec2, to: Vec2, berth: f32) -> bool {
        let steps = (from.distance(to) / 1.2).ceil().max(1.0) as usize;
        (0..=steps).all(|i| self.room(from.lerp(to, i as f32 / steps as f32)) > berth)
    }

    /// Casas y tapias que tocan el cuadro de un punto.
    fn near(&self, at: Vec2) -> impl Iterator<Item = usize> + '_ {
        let cell = (at / PATCH).floor().as_ivec2();
        self.field.near.get(&(cell.x, cell.y)).into_iter().flatten().map(|&index| index as usize)
    }

    /// El edificio que ocupa un punto.
    pub fn building_at(&self, at: Vec2) -> Option<&Building> {
        self.near(at).filter_map(|index| self.buildings.get(index)).find(|house| house.footprint().distance(at) <= 0.0)
    }

    /// Qué se ve en un punto mirando desde arriba. `None` si es campo.
    pub fn look(&self, at: Vec2) -> Option<Look<'_>> {
        if !self.covers(at) {
            return None;
        }
        let spot = self.spot(at);
        if spot.room < 1.0 {
            for index in self.near(at) {
                match self.buildings.get(index) {
                    Some(house) => {
                        let plan = house.footprint();
                        if plan.distance(at) <= 0.0 {
                            let local = plan.local(at);
                            let away = plan.half - local.abs();
                            let sideways = match house.roof {
                                super::Roof::Gable => false,
                                super::Roof::GableFront => true,
                                super::Roof::Hip => away.x < away.y,
                            };
                            let fall =
                                if sideways { plan.along * local.x.signum() } else { plan.along.perp() * local.y.signum() };
                            return Some(Look::Roof(house, fall));
                        }
                    }
                    None => {
                        let fence = &self.fences[index - self.buildings.len()];
                        if fence.footprint().distance(at) <= 0.25 {
                            return Some(Look::Fence);
                        }
                    }
                }
            }
        }
        Some(match spot {
            Spot { paved, .. } if paved < 0.0 => Look::Paved,
            Spot { square, .. } if square < 0.0 => Look::Square,
            Spot { mud, .. } if mud < 0.0 => Look::Mud,
            _ if let Some(mud) = self.green(at) => Look::Green(mud),
            Spot { room, mud, paved, .. } => Look::Yard(1.0 - smoothstep(1.0, 9.0, room.min(mud.min(paved) + 1.0))),
        })
    }

    /// Camino para un tanque que necesita `berth` metros a cada lado de su centro, sin pasar por `avoid` (centro y radio). Va por el
    /// medio de las calles y dobla ancho. Devuelve los puntos por los que pasa, sin el de partida.
    pub fn route(&self, from: Vec2, to: Vec2, berth: f32, avoid: &[(Vec2, f32)]) -> Option<Vec<Vec2>> {
        let field = &self.field;
        if !field.covers(from) || !field.covers(to) {
            return None;
        }
        let cell = |at: Vec2| {
            let grid = ((at - field.corner) / (CELL * PACE as f32)).round().as_ivec2();
            (grid.x, grid.y)
        };
        let place = |(x, y): (i32, i32)| field.corner + Vec2::new(x as f32, y as f32) * CELL * PACE as f32;
        // Se busca alrededor, y no en el pueblo entero: un rodeo más largo no sirve.
        let slack = 90.0 + 0.5 * from.distance(to);
        let last = (field.side as i32 - 1) / PACE;
        let (low, high) = (cell(from.min(to) - slack), cell(from.max(to) + slack));
        let (low, high) = ((low.0.max(0), low.1.max(0)), (high.0.min(last), high.1.min(last)));
        let room = |at: Vec2| {
            let around = avoid.iter().map(|&(center, radius)| center.distance(at) - radius + berth);
            around.fold(field.room(at), f32::min)
        };
        let (start, goal) = (cell(from), cell(to));
        if room(place(goal)) < berth {
            return None;
        }
        let guess = |at: (i32, i32)| place(at).distance(place(goal));
        let mut open = BinaryHeap::from([Open { cost: guess(start), cell: start }]);
        // Lo que cuesta llegar a cada casillero, y desde cuál.
        let (wide, tall) = ((high.0 - low.0) as usize + 1, (high.1 - low.1) as usize + 1);
        let slot = |(x, y): (i32, i32)| (y - low.1) as usize * wide + (x - low.0) as usize;
        let mut best = vec![(f32::INFINITY, start); wide * tall];
        let mut done = vec![false; wide * tall];
        best[slot(start)].0 = 0.0;
        while let Some(Open { cell: here, .. }) = open.pop() {
            if std::mem::replace(&mut done[slot(here)], true) {
                continue;
            }
            if here == goal {
                let mut way = vec![to];
                let mut at = here;
                while at != start {
                    at = best[slot(at)].1;
                    way.push(place(at));
                }
                // El último es el de partida, salvo que ya se esté en el casillero de llegada.
                if way.len() > 1 {
                    way.pop();
                }
                way.reverse();
                return Some(way);
            }
            let cost = best[slot(here)].0;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let next = (here.0 + dx, here.1 + dy);
                if next.0 < low.0 || next.1 < low.1 || next.0 > high.0 || next.1 > high.1 || done[slot(next)] {
                    continue;
                }
                let at = place(next);
                let free = room(at);
                // Si ya está apretado contra algo, puede salir: alcanza con ir hacia donde hay más lugar.
                let leaving = at.distance(from) < 9.0 && free > room(place(here)) && free > 0.6;
                if free < berth && !leaving {
                    continue;
                }
                // Prefiere el medio de la calle, y la calle al campo.
                let tight = ((berth + 2.4 - free) / 2.4).clamp(0.0, 1.0);
                let rough = if field.off_street(at) > 1.0 { 1.35 } else { 1.0 };
                let step = place(here).distance(at) * rough * (1.0 + 2.2 * tight * tight);
                let total = cost + step;
                if total < best[slot(next)].0 {
                    best[slot(next)] = (total, here);
                    open.push(Open { cost: total + guess(next), cell: next });
                }
            }
        }
        None
    }
}
