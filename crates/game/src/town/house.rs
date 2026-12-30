//! Cada casa, a partir de su ficha (`map::town::Building`): paredes con ventanas hundidas, postigos, vidrieras, techo, chimeneas y
//! buhardillas. Los ejes son los de la casa: X a lo largo del frente, Y hacia arriba y Z hacia la calle, con el origen en el medio de la
//! planta y a la altura del piso.

use bevy::prelude::*;
use map::town::{Building, Cover, Masonry, Purpose, Roof, Trade};

use super::shape::{Hole, Paint, Shape, Stuff, bare, paint, wall};

/// Cuánto se hunden los cimientos: el suelo tiene algo de pendiente.
pub const FOUNDATION: f32 = 1.6;
/// Cuánto se hunden las ventanas en la pared.
const RECESS: f32 = 0.20;

const STONE: Paint = paint(Stuff::Ashlar, [0.92, 0.90, 0.86]);
const DARK_WOOD: Paint = paint(Stuff::Planks, [0.62, 0.55, 0.50]);
const IRONWORK: Paint = paint(Stuff::Plain, [0.10, 0.10, 0.11]);

/// Azar propio de cada casa.
struct Luck(u32, u32);

impl Luck {
    fn roll(&mut self) -> f32 {
        self.1 = self.1.wrapping_add(1);
        let mut h = self.0.wrapping_mul(0x9E37_79B1).wrapping_add(self.1.wrapping_mul(0x85EB_CA77));
        h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
        h ^= h >> 15;
        (h >> 8) as f32 / (1u32 << 24) as f32
    }
    fn likely(&mut self, chance: f32) -> bool {
        self.roll() < chance
    }
    fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll()
    }
    fn pick<T: Copy>(&mut self, options: &[T]) -> T {
        options[((self.roll() * options.len() as f32) as usize).min(options.len() - 1)]
    }
}

/// Colores y materiales de una casa.
struct Style {
    wall: Paint,
    /// Marcos de piedra o de ladrillo alrededor de los huecos.
    trim: Paint,
    /// Ventanas.
    frame: Paint,
    shutters: Option<Paint>,
    door: Paint,
    roof: Paint,
    timber: bool,
}

impl Style {
    fn of(house: &Building, luck: &mut Luck) -> Self {
        const PLASTERS: [[f32; 3]; 8] = [
            [1.00, 0.97, 0.90],
            [0.98, 0.91, 0.78],
            [0.95, 0.86, 0.70],
            [0.92, 0.90, 0.86],
            [0.96, 0.85, 0.76],
            [0.86, 0.87, 0.85],
            [0.99, 0.94, 0.82],
            [0.90, 0.80, 0.66],
        ];
        const WOODS: [[f32; 3]; 9] = [
            [0.36, 0.50, 0.42],
            [0.42, 0.53, 0.62],
            [0.55, 0.24, 0.19],
            [0.92, 0.90, 0.84],
            [0.44, 0.34, 0.26],
            [0.62, 0.66, 0.60],
            [0.28, 0.37, 0.33],
            [0.56, 0.60, 0.66],
            [0.70, 0.62, 0.48],
        ];
        let tone = luck.range(0.88, 1.0);
        let shade = |color: [f32; 3]| color.map(|channel| channel * tone);
        let timber = house.masonry == Masonry::Timber;
        let wall = match house.masonry {
            Masonry::Plaster | Masonry::Timber => paint(Stuff::Plaster, shade(luck.pick(&PLASTERS))),
            Masonry::OldPlaster => paint(Stuff::OldPlaster, shade(luck.pick(&PLASTERS))),
            Masonry::Rubble => paint(Stuff::Rubble, shade([1.0, 0.98, 0.95])),
            Masonry::Ashlar => paint(Stuff::Ashlar, shade([1.0, 0.98, 0.94])),
            Masonry::Brick => paint(Stuff::Brick, shade([1.12, 1.10, 1.08])),
            Masonry::Planks => paint(Stuff::Planks, shade([0.95, 0.92, 0.88])),
        };
        let trim = match house.masonry {
            Masonry::Rubble if luck.likely(0.4) => bare(Stuff::Brick),
            Masonry::Timber | Masonry::Planks => DARK_WOOD,
            Masonry::Plaster | Masonry::OldPlaster if luck.likely(0.35) => paint(Stuff::Smooth, [0.80, 0.77, 0.71]),
            _ => STONE,
        };
        let wood = luck.pick(&WOODS);
        let frame = if luck.likely(0.65) { [0.90, 0.88, 0.82] } else { wood };
        let roof = match house.cover {
            Cover::Tile => Stuff::Tile,
            Cover::MossyTile => Stuff::MossyTile,
            Cover::Slate => Stuff::Slate,
            Cover::Iron => Stuff::Iron,
        };
        let roof_tint = if house.cover == Cover::Iron {
            luck.pick(&[[0.75, 0.60, 0.50], [0.85, 0.85, 0.86], [0.66, 0.50, 0.42]])
        } else {
            shade([0.94, 0.96, 1.0])
        };
        Self {
            wall,
            trim,
            frame: paint(Stuff::Painted, frame),
            shutters: luck.likely(0.72).then_some(paint(Stuff::Painted, wood)),
            door: paint(Stuff::Painted, luck.pick(&WOODS).map(|channel| channel * 0.85)),
            roof: paint(roof, roof_tint),
            timber,
        }
    }
}

/// Las cuatro paredes, en este orden.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Front,
    Back,
    Left,
    Right,
}

struct Builder<'a> {
    house: &'a Building,
    style: Style,
    luck: Luck,
    shape: Shape,
    /// Mitad del frente y del fondo.
    half: Vec2,
}

/// Arma la malla de una casa: con todos sus detalles, o la que se ve de lejos.
pub fn build(house: &Building, coarse: bool) -> Shape {
    let mut luck = Luck(house.seed, 0);
    let style = Style::of(house, &mut luck);
    let mut builder = Builder { house, style, luck, shape: Shape::new(coarse), half: Vec2::new(house.width, house.depth) / 2.0 };
    match house.purpose {
        Purpose::House | Purpose::Cottage | Purpose::Shop(_) => builder.home(),
        Purpose::Store(trade) => builder.store(trade),
        Purpose::Barn => builder.barn(),
        Purpose::Shed => builder.shed(),
        Purpose::TownHall => builder.town_hall(),
        Purpose::Church => builder.church(),
    }
    builder.shape
}

impl Builder<'_> {
    /// Se para en una pared: X hacia la derecha mirándola de afuera, Y hacia arriba y Z hacia afuera. Devuelve cuánto mide.
    fn stand(&mut self, side: Side) -> f32 {
        let Vec2 { x, y: z } = self.half;
        let (corner, turn) = match side {
            Side::Front => (Vec3::new(-x, 0.0, z), 0.0),
            Side::Back => (Vec3::new(x, 0.0, -z), std::f32::consts::PI),
            Side::Left => (Vec3::new(-x, 0.0, -z), -std::f32::consts::FRAC_PI_2),
            Side::Right => (Vec3::new(x, 0.0, z), std::f32::consts::FRAC_PI_2),
        };
        self.shape.at(Transform::from_translation(corner).with_rotation(Quat::from_rotation_y(turn)));
        if matches!(side, Side::Front | Side::Back) { 2.0 * x } else { 2.0 * z }
    }

    fn block(&mut self, low: (f32, f32, f32), high: (f32, f32, f32), look: Paint) {
        self.shape.block(low.into(), high.into(), look);
    }

    /// Luz que tendría una ventana de noche: 0 si está apagada.
    fn glow(&mut self) -> f32 {
        if self.luck.likely(self.house.liveliness()) { self.luck.range(0.35, 1.0) } else { 0.0 }
    }

    /// Los costados de un hueco, hasta el fondo.
    fn reveal(&mut self, hole: Hole, deep: f32, look: Paint) {
        if self.shape.coarse {
            return;
        }
        let (Vec2 { x: a, y: b }, Vec2 { x: c, y: d }) = (hole.low, hole.high);
        let p = Vec3::new;
        self.shape.face(&[p(a, b, 0.0), p(a, b, -deep), p(a, d, -deep), p(a, d, 0.0)], look);
        self.shape.face(&[p(c, b, -deep), p(c, b, 0.0), p(c, d, 0.0), p(c, d, -deep)], look);
        self.shape.face(&[p(a, b, 0.0), p(c, b, 0.0), p(c, b, -deep), p(a, b, -deep)], look);
        self.shape.face(&[p(a, d, -deep), p(c, d, -deep), p(c, d, 0.0), p(a, d, 0.0)], look);
    }

    /// Un vidrio con su marco y sus varillas: `panes` cuadros a lo ancho y a lo alto.
    fn glazing(&mut self, hole: Hole, deep: f32, frame: Paint, panes: (u32, u32), glow: f32) {
        let (low, high) = (hole.low, hole.high);
        let deep = if self.shape.coarse { -0.035 } else { deep };
        let p = |x: f32, y: f32| Vec3::new(x, y, -deep);
        let look = Paint { stuff: Stuff::Glass, tint: [1.0; 3], extra: glow };
        let (w, h) = (high.x - low.x, high.y - low.y);
        // La textura cuenta de 0 a 1, para dibujar cortinas; la parte entera hace que ninguna ventana sea igual a otra.
        let id = (self.luck.roll() * 64.0).floor();
        let points = [p(low.x, low.y), p(high.x, low.y), p(high.x, high.y), p(low.x, high.y)];
        self.shape.face_with(&points, &[[id, 1.0], [id + 0.999, 1.0], [id + 0.999, 0.0], [id, 0.0]], Vec3::Z, look);
        if self.shape.coarse {
            return;
        }
        let bar = 0.055;
        let front = -deep + 0.05;
        let mut strip = |a: f32, b: f32, c: f32, d: f32| {
            let q = |x: f32, y: f32| Vec3::new(x, y, front);
            self.shape.face(&[q(a, b), q(c, b), q(c, d), q(a, d)], frame);
        };
        strip(low.x, low.y, high.x, low.y + bar * 1.4);
        strip(low.x, high.y - bar, high.x, high.y);
        strip(low.x, low.y, low.x + bar, high.y);
        strip(high.x - bar, low.y, high.x, high.y);
        for i in 1..panes.0 {
            let x = low.x + w * i as f32 / panes.0 as f32;
            let thick = if panes.0 == 2 { bar } else { bar * 0.5 };
            strip(x - thick, low.y, x + thick, high.y);
        }
        for j in 1..panes.1 {
            let y = low.y + h * j as f32 / panes.1 as f32;
            strip(low.x, y - bar * 0.35, high.x, y + bar * 0.35);
        }
    }

    /// Marco de piedra o de madera, apenas salido de la pared.
    fn surround(&mut self, hole: Hole, wide: f32, look: Paint, sill: bool) {
        let (low, high) = (hole.low, hole.high);
        let out = 0.035;
        self.block((low.x - wide, low.y, 0.0), (low.x, high.y, out), look);
        self.block((high.x, low.y, 0.0), (high.x + wide, high.y, out), look);
        self.block((low.x - wide, high.y, 0.0), (high.x + wide, high.y + wide * 1.25, out + 0.015), look);
        if sill {
            self.block((low.x - wide - 0.03, low.y - 0.11, 0.0), (high.x + wide + 0.03, low.y, 0.10), look);
        }
    }

    fn window(&mut self, hole: Hole, shutters: bool) {
        let glow = self.glow();
        let (trim, frame) = (self.style.trim, self.style.frame);
        self.reveal(hole, RECESS, trim);
        let rows = if hole.high.y - hole.low.y > 1.2 { 3 } else { 2 };
        self.glazing(hole, RECESS - 0.05, frame, (2, rows), glow);
        self.surround(hole, 0.12, trim, true);
        let Some(look) = self.style.shutters.filter(|_| shutters) else { return };
        let (w, h) = (hole.high.x - hole.low.x, hole.high.y - hole.low.y);
        // De noche, con la luz apagada, muchos están cerrados.
        if glow == 0.0 && self.luck.likely(0.28) {
            for (from, to) in [(hole.low.x, hole.low.x + w / 2.0 - 0.01), (hole.low.x + w / 2.0 + 0.01, hole.high.x)] {
                self.block((from, hole.low.y + 0.02, -0.06), (to, hole.high.y - 0.02, 0.0), look);
                self.rails(from, to, hole.low.y, h, 0.0, look);
            }
            return;
        }
        let leaf = w / 2.0;
        for (from, to) in [(hole.low.x - 0.05 - leaf, hole.low.x - 0.05), (hole.high.x + 0.05, hole.high.x + 0.05 + leaf)] {
            // Una torcida cada tanto.
            let sag = if self.luck.likely(0.10) { self.luck.range(-0.09, 0.09) } else { 0.0 };
            let place = self.shape.place;
            let hinge = Vec3::new((from + to) / 2.0, hole.high.y, 0.0);
            self.shape.place = place
                * Transform::from_translation(hinge)
                * Transform::from_rotation(Quat::from_rotation_z(sag))
                * Transform::from_translation(-hinge);
            self.block((from, hole.low.y - 0.03, 0.04), (to, hole.high.y + 0.05, 0.085), look);
            self.rails(from, to, hole.low.y, h, 0.085, look);
            self.shape.place = place;
        }
    }

    /// Travesaños de un postigo o de un portón.
    fn rails(&mut self, from: f32, to: f32, low: f32, tall: f32, front: f32, look: Paint) {
        let dark = Paint { tint: look.tint.map(|channel| channel * 0.86), ..look };
        for t in [0.12, 0.80] {
            let y = low + tall * t;
            self.block((from + 0.03, y, front), (to - 0.03, y + 0.1, front + 0.025), dark);
        }
    }

    fn door(&mut self, hole: Hole, look: Paint, double: bool) {
        let (low, high) = (hole.low, hole.high);
        self.reveal(hole, RECESS, self.style.trim);
        self.surround(hole, 0.16, self.style.trim, false);
        // Banderola con vidrio arriba.
        let glass = Hole { low: Vec2::new(low.x, high.y - 0.42), high };
        let glow = self.glow();
        self.glazing(glass, RECESS - 0.05, look, (3, 1), glow);
        let top = high.y - 0.42;
        let back = -RECESS + 0.02;
        self.block((low.x, low.y, back - 0.05), (high.x, top, back), look);
        let leaves = if double { 2 } else { 1 };
        let wide = (high.x - low.x) / leaves as f32;
        let dark = Paint { tint: look.tint.map(|channel| channel * 0.8), ..look };
        for i in 0..leaves {
            let x = low.x + wide * i as f32;
            for (a, b) in [(0.10, 0.42), (0.50, 0.92)] {
                let (y0, y1) = (low.y + (top - low.y) * a, low.y + (top - low.y) * b);
                self.block((x + 0.12, y0, back), (x + wide - 0.12, y1, back + 0.03), dark);
            }
        }
        let knob = if double { (low.x + high.x) / 2.0 + 0.07 } else { high.x - 0.13 };
        self.block((knob, low.y + 1.0, back), (knob + 0.05, low.y + 1.06, back + 0.07), IRONWORK);
        // Escalón, que llega hasta el suelo aunque haya pendiente.
        self.block((low.x - 0.2, -0.6, 0.0), (high.x + 0.2, low.y - 0.01, 0.38), STONE);
    }

    /// Portón de tablas con sus travesaños.
    fn gate(&mut self, hole: Hole, look: Paint) {
        self.reveal(hole, 0.28, self.style.trim);
        self.surround(hole, 0.2, self.style.trim, false);
        let (low, high) = (hole.low, hole.high);
        let middle = (low.x + high.x) / 2.0;
        for (from, to) in [(low.x, middle - 0.02), (middle + 0.02, high.x)] {
            self.block((from, -0.3, -0.28), (to, high.y, -0.18), look);
            let dark = Paint { tint: look.tint.map(|channel| channel * 0.75), ..look };
            for t in [0.10, 0.48, 0.86] {
                let y = high.y * t;
                self.block((from + 0.04, y, -0.18), (to - 0.04, y + 0.16, -0.13), dark);
            }
            let (a, b) = (Vec3::new(from + 0.1, high.y * 0.14, -0.15), Vec3::new(to - 0.1, high.y * 0.5, -0.15));
            self.shape.beam(a, b, Vec3::Z, Vec2::new(0.02, 0.07), dark);
        }
        self.block((middle + 0.08, 1.05, -0.13), (middle + 0.13, 1.35, -0.07), IRONWORK);
    }

    /// Una pared entera con sus huecos. `tall` es la altura sin el triángulo del techo.
    fn plain_wall(&mut self, side: Side, tall: f32, holes: &[Hole]) -> f32 {
        let long = self.stand(side);
        wall(&mut self.shape, Vec2::new(long, tall), holes, self.style.wall);
        let base = if matches!(self.style.wall.stuff, Stuff::Plaster | Stuff::OldPlaster | Stuff::Planks) {
            paint(Stuff::Rubble, [0.80, 0.78, 0.75])
        } else {
            self.style.wall
        };
        // Los cimientos, y el zócalo que queda a la vista.
        let p = Vec3::new;
        self.shape.face(&[p(0.0, -FOUNDATION, 0.0), p(long, -FOUNDATION, 0.0), p(long, 0.0, 0.0), p(0.0, 0.0, 0.0)], base);
        long
    }

    /// Zócalo de piedra que sobresale, salteando las puertas.
    fn plinth(&mut self, long: f32, tall: f32, doors: &[Hole], look: Paint) {
        let mut from = 0.0;
        let mut doors: Vec<_> = doors.iter().filter(|hole| hole.low.y < tall).map(|hole| (hole.low.x, hole.high.x)).collect();
        doors.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (a, b) in doors.into_iter().chain([(long, long)]) {
            if a - from > 0.1 {
                self.block((from, -FOUNDATION, 0.0), (a, tall, 0.045), look);
            }
            from = b;
        }
    }

    /// Piedras alternadas en una esquina de la pared.
    fn quoins(&mut self, x: f32, inward: f32, tall: f32, look: Paint) {
        let step = 0.40;
        for i in 0..(tall / step) as usize {
            let long = if i % 2 == 0 { 0.52 } else { 0.30 };
            let y = i as f32 * step;
            let (a, b) = if inward > 0.0 { (x - 0.03, x + long) } else { (x - long, x + 0.03) };
            self.block((a, y + 0.012, 0.0), (b, y + step - 0.012, 0.03), look);
        }
    }

    /// Entramado de madera de una pared, de `low` a `high`, sin tapar los huecos.
    fn timbers(&mut self, long: f32, floors: &[(f32, f32)], holes: &[Hole]) {
        let (half, out) = (0.085, 0.03);
        for &(low, high) in floors {
            for y in [low, high - 0.17] {
                self.block((0.0, y, 0.0), (long, y + 0.17, out + 0.01), DARK_WOOD);
            }
            let count = (long / 1.05).round().max(2.0) as usize;
            let mut posts = Vec::new();
            for i in 0..=count {
                let x = (long * i as f32 / count as f32).clamp(half, long - half);
                let here =
                    |hole: &&Hole| hole.high.y > low && hole.low.y < high && x > hole.low.x - 0.22 && x < hole.high.x + 0.22;
                match holes.iter().find(here) {
                    Some(hole) => {
                        for (from, to) in [(low, hole.low.y - 0.12), (hole.high.y + 0.16, high)] {
                            if to - from > 0.25 {
                                self.block((x - half, from, 0.0), (x + half, to, out), DARK_WOOD);
                            }
                        }
                    }
                    None => {
                        self.block((x - half, low, 0.0), (x + half, high, out), DARK_WOOD);
                        posts.push((i, x));
                    }
                }
            }
            // Riostras en diagonal en las puntas y en algunos paños ciegos.
            for pair in posts.windows(2) {
                let ((i, a), (j, b)) = (pair[0], pair[1]);
                let edge = i == 0 || j == count;
                if j == i + 1 && (edge || self.luck.likely(0.35)) && b - a > 0.5 {
                    let (from, to) = if i == 0 || (!edge && self.luck.likely(0.5)) { (a, b) } else { (b, a) };
                    let p = |x: f32, y: f32| Vec3::new(x, y, out * 0.4);
                    self.shape.beam(p(from, low + 0.2), p(to, high - 0.2), Vec3::Z, Vec2::new(out * 0.5, 0.07), DARK_WOOD);
                }
            }
        }
    }

    /// Ventanas repartidas en un piso, salteando lo que ya está ocupado.
    fn row(&mut self, long: f32, low: f32, size: Vec2, count: usize, taken: &[Hole]) -> Vec<Hole> {
        let holes = (0..count).map(|i| {
            let x = long * (i as f32 + 0.5) / count as f32;
            Hole { low: Vec2::new(x - size.x / 2.0, low), high: Vec2::new(x + size.x / 2.0, low + size.y) }
        });
        holes
            .filter(|hole| {
                hole.low.x > 0.35
                    && hole.high.x < long - 0.35
                    && taken.iter().all(|other| {
                        hole.high.x + 0.3 < other.low.x || hole.low.x - 0.3 > other.high.x || hole.low.y > other.high.y
                    })
            })
            .collect()
    }

    /// Casa de vivienda, con o sin negocio abajo.
    fn home(&mut self) {
        let house = self.house;
        let (ground, upper) = house.storeys();
        let eaves = house.eaves();
        let shop = if let Purpose::Shop(trade) = house.purpose { Some(trade) } else { None };
        let long = 2.0 * self.half.x;
        let size = if house.purpose == Purpose::Cottage { Vec2::new(0.95, 1.15) } else { Vec2::new(1.0, 1.55) };
        let columns = ((long / 2.5).round() as usize).max(2);
        // Frente.
        let mut holes = Vec::new();
        let mut door = None;
        let mut display = Vec::new();
        if shop.is_some() {
            let (w, left) = (long - 0.9, 0.45);
            let entry = self.luck.pick(&[0.0, 1.0, 2.0]) / 2.0;
            let glass = w - 1.35;
            let start = left + glass * entry;
            door = Some(Hole { low: Vec2::new(start + 0.15, 0.12), high: Vec2::new(start + 1.2, 2.75) });
            for (a, b) in [(left, start), (start + 1.35, left + w)] {
                if b - a > 0.8 {
                    display.push(Hole { low: Vec2::new(a, 0.62), high: Vec2::new(b, 2.75) });
                }
            }
        } else {
            let spot = self.luck.pick(&[0, columns - 1, columns / 2]);
            let x = long * (spot as f32 + 0.5) / columns as f32;
            door = door.or(Some(Hole { low: Vec2::new(x - 0.52, 0.14), high: Vec2::new(x + 0.52, 2.5) }));
        }
        let mut taken: Vec<Hole> = door.into_iter().chain(display.iter().copied()).collect();
        if shop.is_none() {
            let low = if house.purpose == Purpose::Cottage { 0.95 } else { 0.9 };
            holes.extend(self.row(long, low, Vec2::new(size.x, size.y.min(ground - 1.4)), columns, &taken));
        }
        for floor in 1..house.floors.max(1) {
            let base = ground + upper * (floor - 1) as f32;
            let tall = if floor + 1 == house.floors && house.floors > 2 { size.y - 0.3 } else { size.y };
            holes.extend(self.row(long, base + 0.72, Vec2::new(size.x, tall), columns, &[]));
        }
        taken.extend(&holes);
        self.plain_wall(Side::Front, eaves, &taken);
        let storeys: Vec<_> = (0..house.floors.max(1))
            .map(|i| if i == 0 { (0.4, ground) } else { (ground + upper * (i - 1) as f32, ground + upper * i as f32) })
            .collect();
        if self.style.timber {
            let from = if shop.is_some() { 1 } else { 0 };
            self.timbers(long, &storeys[from.min(storeys.len())..], &taken);
        }
        for &hole in &holes {
            self.window(hole, true);
        }
        match shop {
            Some(trade) => self.shopfront(trade, long, door, &display),
            None => {
                if let Some(hole) = door {
                    let look = self.style.door;
                    self.door(hole, look, false);
                }
                let base = if self.style.trim.stuff == Stuff::Planks { paint(Stuff::Rubble, [0.9; 3]) } else { self.style.trim };
                self.plinth(long, 0.4, door.as_slice(), base);
            }
        }
        if !self.style.timber && self.style.wall.stuff != Stuff::Rubble {
            // Esquinas de piedra y una moldura entre los pisos.
            let quoined = self.luck.likely(0.6);
            let from = if shop.is_some() { ground } else { 0.4 };
            let place = self.shape.place;
            if quoined {
                self.shape.place = place * Transform::from_xyz(0.0, from, 0.0);
                self.quoins(0.0, 1.0, eaves - from, self.style.trim);
                self.quoins(long, -1.0, eaves - from, self.style.trim);
                self.shape.place = place;
            }
            for floor in 1..house.floors {
                let y = ground + upper * (floor - 1) as f32;
                self.block((0.0, y - 0.02, 0.0), (long, y + 0.14, 0.05), self.style.trim);
            }
        }
        self.block((0.0, eaves - 0.2, 0.0), (long, eaves, 0.09), if self.style.timber { DARK_WOOD } else { self.style.trim });

        self.other_walls(eaves, &storeys, size);
        self.pitched_roof(eaves);
        self.chimneys();
        let tall_enough = house.pitch > 0.88 && house.roof == Roof::Gable;
        if tall_enough && matches!(house.purpose, Purpose::House | Purpose::Shop(_)) && self.luck.likely(0.6) {
            self.dormers(eaves, columns.min(3));
        }
    }

    /// Fondo y costados.
    fn other_walls(&mut self, eaves: f32, storeys: &[(f32, f32)], size: Vec2) {
        for side in [Side::Back, Side::Left, Side::Right] {
            let joined = (side == Side::Left && self.house.joined[0]) || (side == Side::Right && self.house.joined[1]);
            let long = self.stand(side);
            let mut holes = Vec::new();
            let mut door = None;
            if !joined {
                if side == Side::Back {
                    let x = long * self.luck.range(0.25, 0.75);
                    door = Some(Hole { low: Vec2::new(x - 0.48, 0.14), high: Vec2::new(x + 0.48, 2.4) });
                }
                for (i, &(base, _)) in storeys.iter().enumerate() {
                    let low = if i == 0 { 0.95 } else { base + 0.75 };
                    let count = ((long / 3.4).round() as usize).max(1);
                    let row = self.row(long, low, Vec2::new(size.x * 0.92, size.y * 0.82), count, door.as_slice());
                    let keep = if side == Side::Back { 0.85 } else { 0.5 };
                    holes.extend(row.into_iter().filter(|_| self.luck.likely(keep)));
                }
            }
            let taken: Vec<Hole> = door.into_iter().chain(holes.iter().copied()).collect();
            self.plain_wall(side, eaves, &taken);
            if joined {
                continue;
            }
            if self.style.timber {
                self.timbers(long, storeys, &taken);
            }
            for &hole in &holes {
                self.window(hole, side == Side::Back);
            }
            if let Some(hole) = door {
                let look = self.style.door;
                self.door(hole, look, false);
            }
        }
    }

    /// Frente de negocio: madera pintada, vidrieras y el cartel.
    fn shopfront(&mut self, trade: Trade, long: f32, door: Option<Hole>, display: &[Hole]) {
        const FRONTS: [[f32; 3]; 12] = [
            [0.42, 0.13, 0.12],
            [0.62, 0.48, 0.26],
            [0.16, 0.32, 0.23],
            [0.50, 0.15, 0.13],
            [0.40, 0.17, 0.12],
            [0.20, 0.38, 0.31],
            [0.18, 0.24, 0.34],
            [0.36, 0.30, 0.26],
            [0.24, 0.20, 0.19],
            [0.17, 0.26, 0.29],
            [0.5, 0.45, 0.4],
            [0.5, 0.45, 0.4],
        ];
        let index = Trade::ALL.iter().position(|&other| other == trade).unwrap_or_default();
        let look = paint(Stuff::Painted, FRONTS[index].map(|channel| (channel * 1.35).min(1.0)));
        let dark = Paint { tint: look.tint.map(|channel| channel * 0.78), ..look };
        let out = 0.10;
        let lively = self.house.liveliness();
        for &hole in display {
            self.reveal(hole, 0.16, dark);
            // La vidriera queda encendida más seguido que las ventanas.
            let glow = if self.luck.likely(lively) { self.luck.range(0.7, 1.0) } else { 0.0 };
            let panes = ((hole.high.x - hole.low.x) / 1.1).round().max(1.0) as u32;
            self.glazing(hole, 0.12, look, (panes, 1), glow);
            // Zócalo con molduras.
            self.block((hole.low.x - 0.08, -0.4, 0.0), (hole.high.x + 0.08, hole.low.y, out), look);
            self.block((hole.low.x + 0.08, 0.18, out), (hole.high.x - 0.08, hole.low.y - 0.14, out + 0.03), dark);
            self.block((hole.low.x - 0.1, hole.low.y, 0.0), (hole.high.x + 0.1, hole.low.y + 0.06, out + 0.07), look);
        }
        if let Some(hole) = door {
            self.reveal(hole, 0.3, dark);
            let glow = if self.luck.likely(lively) { 0.8 } else { 0.0 };
            let glass = Hole { low: Vec2::new(hole.low.x, 0.95), high: hole.high };
            self.glazing(glass, 0.27, look, (2, 2), glow);
            self.block((hole.low.x, hole.low.y, -0.30), (hole.high.x, 0.95, -0.22), look);
            self.block((hole.low.x - 0.05, -0.6, 0.0), (hole.high.x + 0.05, hole.low.y - 0.01, 0.34), STONE);
        }
        // Pilares a los costados y entre las aberturas.
        let mut edges: Vec<f32> = vec![0.32, long - 0.32];
        edges.extend(door.iter().flat_map(|hole| [hole.low.x - 0.07, hole.high.x + 0.07]));
        for x in edges {
            self.block((x - 0.1, -0.4, 0.0), (x + 0.1, 2.78, out + 0.04), look);
        }
        // Cornisa y cartel.
        self.block((0.18, 2.75, 0.0), (long - 0.18, 3.38, out + 0.05), look);
        self.block((0.10, 3.38, 0.0), (long - 0.10, 3.50, 0.34), dark);
        let wide = (long - 0.7).min(0.52 * 8.0);
        let (x, y, z) = (long / 2.0, 3.065, out + 0.065);
        self.sign(Vec3::new(x, y, z), Vec2::new(wide, wide / 8.0), index);
        // Toldo.
        if matches!(trade, Trade::Cafe | Trade::Bakery | Trade::Butcher | Trade::Grocer | Trade::Hotel) && self.luck.likely(0.75)
        {
            let cloth = paint(
                Stuff::Smooth,
                self.luck.pick(&[[0.70, 0.28, 0.22], [0.86, 0.80, 0.66], [0.34, 0.45, 0.36], [0.75, 0.62, 0.38]]),
            );
            let (a, b, top, low, reach) = (0.3, long - 0.3, 2.72, 2.22, 1.35);
            let p = Vec3::new;
            let slab = [p(a, low, reach), p(b, low, reach), p(b, top, 0.12), p(a, top, 0.12)];
            self.shape.face(&slab, cloth);
            let under: Vec<_> = slab.iter().rev().map(|&point| point - Vec3::Y * 0.02).collect();
            self.shape.face(&under, Paint { tint: cloth.tint.map(|channel| channel * 0.6), ..cloth });
            let hem = low - 0.18;
            self.shape.face(&[p(a, hem, reach), p(b, hem, reach), p(b, low, reach), p(a, low, reach)], cloth);
            self.shape.face(&[p(b, hem, reach), p(a, hem, reach), p(a, low, reach), p(b, low, reach)], cloth);
            for x in [a, b] {
                self.shape.beam(p(x, 2.1, 0.05), p(x, low, reach), Vec3::X, Vec2::splat(0.015), IRONWORK);
            }
        }
    }

    /// Un cartel, centrado en un punto de la pared.
    fn sign(&mut self, at: Vec3, size: Vec2, index: usize) {
        let look = Paint { stuff: Stuff::Sign, tint: [1.0; 3], extra: index as f32 };
        let (x, y) = (size.x / 2.0, size.y / 2.0);
        let points =
            [at + Vec3::new(-x, -y, 0.0), at + Vec3::new(x, -y, 0.0), at + Vec3::new(x, y, 0.0), at + Vec3::new(-x, y, 0.0)];
        let (top, bottom) = ((index as f32 + 0.02) / 12.0, (index as f32 + 0.98) / 12.0);
        self.shape.face_with(&points, &[[0.004, bottom], [0.996, bottom], [0.996, top], [0.004, top]], Vec3::Z, look);
    }

    /// Techo a dos o a cuatro aguas, con aleros y los triángulos de las paredes.
    fn pitched_roof(&mut self, eaves: f32) {
        self.shape.at(Transform::IDENTITY);
        let (roof, wall) = (self.style.roof, self.style.wall);
        let pitch = self.house.pitch;
        // En estos ejes la cumbrera corre sobre X; si el triángulo da a la calle, la casa se mira de costado.
        let (run, long, turn) = match self.house.roof {
            Roof::GableFront => (self.half.x, self.half.y, std::f32::consts::FRAC_PI_2),
            _ => (self.half.y, self.half.x, 0.0),
        };
        let place = Transform::from_rotation(Quat::from_rotation_y(turn));
        self.shape.at(place);
        let ridge = eaves + run * pitch;
        // Lo que sobresale: nada donde hay otra casa pegada.
        let joined = if turn == 0.0 { self.house.joined } else { [false; 2] };
        let side_joined = if turn == 0.0 { [false; 2] } else { self.house.joined };
        let over = |joined: bool, usual: f32| if joined { 0.02 } else { usual };
        let (left, right) = (long + over(joined[0], 0.28), long + over(joined[1], 0.28));
        let p = Vec3::new;
        let thick = 0.13;
        if self.house.roof == Roof::Hip {
            let out = 0.45;
            let (x, z, y) = (long + out, run + out, eaves - out * pitch + thick);
            let top = ridge + thick;
            let crest = (long - run).max(0.0);
            self.shape.face(&[p(-x, y, z), p(x, y, z), p(crest, top, 0.0), p(-crest, top, 0.0)], roof);
            self.shape.face(&[p(x, y, -z), p(-x, y, -z), p(-crest, top, 0.0), p(crest, top, 0.0)], roof);
            self.shape.face(&[p(x, y, z), p(x, y, -z), p(crest, top, 0.0)], roof);
            self.shape.face(&[p(-x, y, -z), p(-x, y, z), p(-crest, top, 0.0)], roof);
            // Cornisa que cierra el alero.
            self.block((-x, y - 0.22, -z), (x, y, z), self.style.trim);
            let under = [p(-x, y - 0.22, -z), p(x, y - 0.22, -z), p(x, y - 0.22, z), p(-x, y - 0.22, z)];
            self.shape.face(&under, self.style.trim);
            return;
        }
        for (sign, joined) in [(1.0, side_joined[1]), (-1.0, side_joined[0])] {
            let out = over(joined, 0.38);
            let (z, y) = ((run + out) * sign, eaves - out * pitch);
            let (a, b) = if sign > 0.0 { (-left, right) } else { (right, -left) };
            let up = Vec3::Y * thick;
            let slab = [p(a, y, z), p(b, y, z), p(b, ridge, 0.0), p(a, ridge, 0.0)];
            self.shape.face(&slab.map(|point| point + up), roof);
            // Por debajo se ven las tablas del alero.
            let under = [slab[3], slab[2], slab[1], slab[0]];
            self.shape.face(&under, DARK_WOOD);
            self.shape.face(&[slab[0], slab[1], slab[1] + up, slab[0] + up], DARK_WOOD);
            let edges = [[slab[1], slab[2], slab[2] + up, slab[1] + up], [slab[3], slab[0], slab[0] + up, slab[3] + up]];
            for edge in edges {
                self.shape.face(&edge, DARK_WOOD);
            }
            if !joined && self.house.purpose != Purpose::Shed {
                // Canaleta de cinc.
                let gutter = paint(Stuff::Plain, [0.36, 0.38, 0.39]);
                let at = p(0.0, y + 0.02, z + 0.06 * sign);
                self.shape.beam(at + Vec3::X * -left, at + Vec3::X * right, Vec3::Z, Vec2::splat(0.055), gutter);
            }
        }
        // Tejas de la cumbrera.
        let cap = if roof.stuff == Stuff::Slate {
            paint(Stuff::Plain, [0.40, 0.42, 0.45])
        } else {
            Paint { tint: roof.tint.map(|c| c * 0.86), ..roof }
        };
        for sign in [1.0, -1.0] {
            let (a, b) = if sign > 0.0 { (-left, right) } else { (right, -left) };
            let y = ridge + thick;
            let low = y - 0.16 * pitch + 0.05;
            self.shape.face(&[p(a, low, 0.16 * sign), p(b, low, 0.16 * sign), p(b, y + 0.05, 0.0), p(a, y + 0.05, 0.0)], cap);
        }
        // Los triángulos de las paredes, con una ventanita en los que dan al aire.
        for (sign, joined) in [(1.0, joined[1]), (-1.0, joined[0])] {
            let turn = Quat::from_rotation_y(sign * std::f32::consts::FRAC_PI_2);
            self.shape.at(place * Transform::from_xyz(sign * long, eaves, 0.0).with_rotation(turn));
            let tall = ridge - eaves;
            self.shape.face(&[p(-run, 0.0, 0.0), p(run, 0.0, 0.0), p(0.0, tall, 0.0)], wall);
            if joined || tall < 1.9 {
                continue;
            }
            if self.style.timber {
                self.block((-run, 0.0, 0.0), (run, 0.17, 0.04), DARK_WOOD);
                self.block((-0.08, 0.0, 0.0), (0.08, tall - 0.1, 0.03), DARK_WOOD);
                for side in [-1.0, 1.0] {
                    let x = side * run * 0.45;
                    self.block((x - 0.08, 0.0, 0.0), (x + 0.08, tall * 0.53, 0.03), DARK_WOOD);
                }
            } else if tall > 2.6 {
                let size = Vec2::new(0.62, 0.8);
                let hole = Hole { low: Vec2::new(-size.x / 2.0, 0.65), high: Vec2::new(size.x / 2.0, 0.65 + size.y) };
                // Va apoyada sobre la pared, que ahí no tiene hueco.
                let glow = self.glow();
                let place = self.shape.place;
                self.shape.place = place * Transform::from_xyz(0.0, 0.0, 0.03);
                self.glazing(hole, 0.0, self.style.frame, (2, 2), glow);
                self.shape.place = place;
                self.surround(hole, 0.12, self.style.trim, true);
            }
        }
    }

    fn chimneys(&mut self) {
        self.shape.at(Transform::IDENTITY);
        let ridge = self.house.ridge();
        let along_front = self.house.roof == Roof::Gable;
        let long = if along_front { self.half.x } else { self.half.y };
        let ends: &[f32] = if self.luck.likely(0.45) { &[-1.0, 1.0] } else { self.luck.pick(&[&[1.0], &[-1.0]]) };
        let look = if self.luck.likely(0.7) { bare(Stuff::Brick) } else { STONE };
        for &end in ends {
            let at = end * (long - 0.55);
            let (x, z) = if along_front { (at, 0.0) } else { (0.0, at) };
            let (w, d) = if along_front { (0.32, 0.55) } else { (0.55, 0.32) };
            let top = ridge + self.luck.range(0.9, 1.5);
            self.block((x - w, ridge - 1.0, z - d), (x + w, top, z + d), look);
            self.block((x - w - 0.07, top - 0.22, z - d - 0.07), (x + w + 0.07, top - 0.08, z + d + 0.07), look);
            for t in [-0.5, 0.5] {
                let pot = Vec3::new(x + if along_front { 0.0 } else { t * w }, top, z + if along_front { t * d } else { 0.0 });
                self.shape.lathe(pot, &[(0.12, 0.0), (0.09, 0.42), (0.0, 0.40)], 6, paint(Stuff::Plain, [0.52, 0.27, 0.18]));
            }
        }
    }

    /// Buhardillas sobre el agua que da a la calle.
    fn dormers(&mut self, eaves: f32, count: usize) {
        let (pitch, run, long) = (self.house.pitch, self.half.y, 2.0 * self.half.x);
        let (half, tall) = (0.62, 1.35);
        let front = run - 0.75;
        let base = eaves + (run - front) * pitch + 0.10;
        // Hasta dónde entra en el techo.
        let deep = tall / pitch;
        let p = Vec3::new;
        for i in 0..count {
            let x = -long / 2.0 + long * (i as f32 + 0.5) / count as f32;
            self.shape.at(Transform::from_xyz(x, base, front));
            let look = if self.style.roof.stuff == Stuff::Slate { self.style.roof } else { self.style.wall };
            self.shape.face(&[p(half, 0.0, 0.0), p(half, tall, -deep), p(half, tall, 0.0)], look);
            self.shape.face(&[p(-half, 0.0, 0.0), p(-half, tall, 0.0), p(-half, tall, -deep)], look);
            let hole = Hole { low: Vec2::new(-half + 0.13, 0.12), high: Vec2::new(half - 0.13, tall - 0.05) };
            let glow = self.glow();
            self.glazing(hole, 0.06, self.style.frame, (2, 2), glow);
            let frame = self.style.frame;
            self.block((-half, 0.0, -0.08), (hole.low.x, tall, 0.02), frame);
            self.block((hole.high.x, 0.0, -0.08), (half, tall, 0.02), frame);
            self.block((-half, 0.0, -0.08), (half, 0.12, 0.05), frame);
            // Techito a dos aguas.
            let (out, rise) = (0.14, 0.52);
            let back = -(tall + rise) / pitch;
            for side in [1.0, -1.0] {
                let edge = (half + out) * side;
                let low = tall - out * rise / half;
                let (a, b) = (p(edge, low, out), p(edge, low, -low / pitch));
                let (c, d) = (p(0.0, tall + rise, back), p(0.0, tall + rise, out));
                let points = if side > 0.0 { [a, b, c, d] } else { [d, c, b, a] };
                self.shape.face(&points, self.style.roof);
            }
            self.shape.face(&[p(-half, tall, 0.02), p(half, tall, 0.02), p(0.0, tall + rise, 0.02)], frame);
        }
    }

    /// Depósito o taller: portón grande, ventanas altas y el nombre pintado.
    fn store(&mut self, trade: Trade) {
        let eaves = self.house.eaves();
        let long = 2.0 * self.half.x;
        let gate = Hole { low: Vec2::new(long / 2.0 - 1.9, 0.0), high: Vec2::new(long / 2.0 + 1.9, 3.5) };
        let mut holes = self.row(long, 1.5, Vec2::new(1.3, 1.4), 3, &[gate]);
        self.plain_wall(Side::Front, eaves, &[&[gate][..], &holes[..]].concat());
        let look = self.style.door;
        self.gate(gate, Paint { stuff: Stuff::Planks, ..look });
        for &hole in &holes {
            self.window(hole, false);
        }
        let index = Trade::ALL.iter().position(|&other| other == trade).unwrap_or_default();
        self.sign(Vec3::new(long / 2.0, eaves - 0.35, 0.06), Vec2::new(5.6, 0.7), index);
        self.quoins(0.0, 1.0, eaves, STONE);
        self.quoins(long, -1.0, eaves, STONE);
        for side in [Side::Back, Side::Left, Side::Right] {
            let joined = (side == Side::Left && self.house.joined[0]) || (side == Side::Right && self.house.joined[1]);
            let long = self.stand(side);
            holes = if joined { Vec::new() } else { self.row(long, 2.4, Vec2::new(1.7, 1.3), (long / 4.0) as usize, &[]) };
            self.plain_wall(side, eaves, &holes);
            for &hole in &holes {
                self.window(hole, false);
            }
        }
        self.pitched_roof(eaves);
    }

    fn barn(&mut self) {
        let eaves = self.house.eaves();
        for side in [Side::Front, Side::Back, Side::Left, Side::Right] {
            let long = self.stand(side);
            let gate = Hole { low: Vec2::new(long / 2.0 - 1.6, 0.0), high: Vec2::new(long / 2.0 + 1.6, 3.4) };
            let joined = (side == Side::Left && self.house.joined[0]) || (side == Side::Right && self.house.joined[1]);
            let (gates, slits) = match side {
                Side::Front => (vec![gate], self.row(long, 1.6, Vec2::new(0.55, 0.9), 4, &[gate])),
                _ if joined => (vec![], vec![]),
                _ => (vec![], self.row(long, 1.7, Vec2::new(0.55, 0.9), 2, &[])),
            };
            self.plain_wall(side, eaves, &[&gates[..], &slits[..]].concat());
            if self.style.timber && !joined {
                self.timbers(long, &[(0.4, eaves)], &[&gates[..], &slits[..]].concat());
            }
            for &hole in &gates {
                let look = self.style.door;
                self.gate(hole, Paint { stuff: Stuff::Planks, ..look });
            }
            for &hole in &slits {
                self.window(hole, false);
            }
            if self.style.wall.stuff == Stuff::Rubble && !joined {
                self.quoins(0.0, 1.0, eaves, self.style.trim);
                self.quoins(long, -1.0, eaves, self.style.trim);
            }
        }
        self.pitched_roof(eaves);
    }

    fn shed(&mut self) {
        let eaves = self.house.eaves();
        for side in [Side::Front, Side::Back, Side::Left, Side::Right] {
            let long = self.stand(side);
            let hole = Hole { low: Vec2::new(long / 2.0 - 0.7, 0.0), high: Vec2::new(long / 2.0 + 0.7, 2.0) };
            let holes = if side == Side::Front { vec![hole] } else { vec![] };
            self.plain_wall(side, eaves, &holes);
            for &hole in &holes {
                self.gate(hole, DARK_WOOD);
            }
        }
        self.pitched_roof(eaves);
    }

    fn town_hall(&mut self) {
        let house = self.house;
        let (ground, upper) = house.storeys();
        let eaves = house.eaves();
        let long = 2.0 * self.half.x;
        let door = Hole { low: Vec2::new(long / 2.0 - 0.95, 0.6), high: Vec2::new(long / 2.0 + 0.95, 3.4) };
        let mut holes = self.row(long, 1.1, Vec2::new(1.15, 2.0), 5, &[door]);
        holes.extend(self.row(long, ground + 0.75, Vec2::new(1.15, 2.1), 5, &[]));
        self.plain_wall(Side::Front, eaves, &[&[door][..], &holes[..]].concat());
        for &hole in &holes {
            self.window(hole, false);
        }
        self.door(door, paint(Stuff::Painted, [0.26, 0.32, 0.40]), true);
        for step in 0..3 {
            let (out, y) = (1.35 - 0.4 * step as f32, 0.2 * (step + 1) as f32);
            self.block((long / 2.0 - 1.9, -0.6, 0.0), (long / 2.0 + 1.9, y - 0.02, out), STONE);
        }
        self.quoins(0.0, 1.0, eaves, STONE);
        self.quoins(long, -1.0, eaves, STONE);
        self.block((0.0, ground - 0.05, 0.0), (long, ground + 0.22, 0.12), STONE);
        self.block((-0.1, eaves - 0.45, 0.0), (long + 0.1, eaves, 0.30), STONE);
        self.plinth(long, 0.6, &[door], STONE);
        // Balcón.
        let (a, b) = (long / 2.0 - 1.7, long / 2.0 + 1.7);
        self.block((a, ground + 0.22, 0.0), (b, ground + 0.42, 1.0), STONE);
        for i in 0..=16 {
            let x = a + 0.05 + (b - a - 0.1) * i as f32 / 16.0;
            self.block((x - 0.012, ground + 0.42, 0.93), (x + 0.012, ground + 1.35, 0.955), IRONWORK);
        }
        self.block((a, ground + 1.35, 0.90), (b, ground + 1.41, 0.98), IRONWORK);
        // Frontón con el reloj.
        let p = Vec3::new;
        let (c, base) = (long / 2.0, eaves);
        let depth = 0.35;
        self.block((c - 2.0, base, -1.4), (c + 2.0, base + 1.5, depth), STONE);
        self.shape.face(&[p(c - 2.2, base + 1.5, depth), p(c + 2.2, base + 1.5, depth), p(c, base + 2.7, depth)], STONE);
        for (x, y) in [(2.2, 1.0), (-2.2, -1.0)] {
            let (low, top) = (p(c + x, base + 1.5, depth + 0.1), p(c, base + 2.75, depth + 0.1));
            let back = Vec3::Z * 1.9;
            let slab = if y > 0.0 { [low, low - back, top - back, top] } else { [top, top - back, low - back, low] };
            self.shape.face(&slab, self.style.roof);
        }
        self.clock(p(c, base + 1.05, depth + 0.01), 0.62);
        self.flag(p(c, ground + 1.3, 0.95));
        let storeys = [(0.6, ground), (ground, ground + upper)];
        self.other_walls(eaves, &storeys, Vec2::new(1.1, 1.9));
        self.pitched_roof(eaves);
        // Campanario chico en la cumbre.
        self.shape.at(Transform::from_xyz(0.0, house.ridge() - 0.6, 0.0));
        let white = paint(Stuff::Painted, [0.86, 0.85, 0.80]);
        self.block((-0.75, 0.0, -0.75), (0.75, 1.1, 0.75), white);
        for (x, z) in [(-0.62, -0.62), (0.62, -0.62), (0.62, 0.62), (-0.62, 0.62)] {
            self.block((x - 0.09, 1.1, z - 0.09), (x + 0.09, 2.3, z + 0.09), white);
        }
        self.shape.lathe(
            p(0.0, 1.35, 0.0),
            &[(0.34, 0.0), (0.24, 0.3), (0.12, 0.55), (0.0, 0.6)],
            8,
            paint(Stuff::Plain, [0.42, 0.34, 0.18]),
        );
        self.shape.lathe(p(0.0, 2.3, 0.0), &[(1.1, 0.0), (0.45, 0.65), (0.0, 1.9)], 8, self.style.roof);
        self.chimneys();
    }

    /// Bandera francesa en un asta inclinada.
    fn flag(&mut self, at: Vec3) {
        let tip = at + Vec3::new(0.0, 2.0, 1.5);
        self.shape.beam(at, tip, Vec3::X, Vec2::splat(0.025), paint(Stuff::Painted, [0.8; 3]));
        let (drop, wide) = (Vec3::new(0.0, -1.15, 0.10), (at - tip) * 0.66 / 3.0);
        for (i, tint) in [[0.12, 0.18, 0.42], [0.88, 0.87, 0.83], [0.62, 0.12, 0.12]].into_iter().enumerate() {
            // Cuelga: cada franja se dobla un poco para un lado.
            let sway = |k: usize| Vec3::X * [0.0, 0.10, -0.05, 0.07][k];
            let corner = |k: usize| tip + wide * k as f32;
            let (a, b) = (corner(i), corner(i + 1));
            let points = [b, a, a + drop + sway(i), b + drop + sway(i + 1)];
            let look = paint(Stuff::Smooth, tint);
            self.shape.face(&points, look);
            self.shape.face(&[points[3], points[2], points[1], points[0]], look);
        }
    }

    fn clock(&mut self, at: Vec3, radius: f32) {
        let place = self.shape.place;
        self.shape.place =
            place * Transform::from_translation(at).with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        self.shape.lathe(
            Vec3::ZERO,
            &[(radius * 1.12, 0.0), (radius * 1.12, 0.06), (0.0, 0.06)],
            20,
            paint(Stuff::Plain, [0.16; 3]),
        );
        self.shape.lathe(
            Vec3::ZERO,
            &[(radius, 0.06), (radius, 0.075), (0.0, 0.075)],
            20,
            paint(Stuff::Plain, [0.88, 0.86, 0.78]),
        );
        self.shape.place = place * Transform::from_translation(at + Vec3::Z * 0.09);
        for (turn, long, wide) in [(0.9f32, 0.52, 0.045), (4.0, 0.78, 0.03)] {
            let way = Vec3::new(turn.sin(), turn.cos(), 0.0) * radius;
            self.shape.beam(way * -0.12, way * long, Vec3::Z, Vec2::new(0.008, wide), IRONWORK);
        }
        for hour in 0..12 {
            let angle = hour as f32 * std::f32::consts::TAU / 12.0;
            let way = Vec3::new(angle.sin(), angle.cos(), 0.0) * radius;
            self.shape.beam(way * 0.80, way * 0.93, Vec3::Z, Vec2::new(0.006, 0.02), IRONWORK);
        }
        self.shape.place = place;
    }

    /// Ventana ojival, apoyada sobre la pared: piedra alrededor y vidrio adentro.
    fn lancet(&mut self, x: f32, low: f32, wide: f32, tall: f32, glow: f32) {
        let outline = |half: f32, base: f32, top: f32, z: f32| {
            let spring = top - half * 1.7;
            let mut points = vec![Vec3::new(x - half, base, z), Vec3::new(x + half, base, z)];
            for t in [0.0, 0.35, 0.7, 1.0] {
                // Medio arco apuntado.
                points.push(Vec3::new(
                    x + half * (1.0 - t * t),
                    spring + (top - spring) * f32::sin(t * std::f32::consts::FRAC_PI_2),
                    z,
                ));
            }
            for t in [0.7, 0.35, 0.0] {
                points.push(Vec3::new(
                    x - half * (1.0 - t * t),
                    spring + (top - spring) * f32::sin(t * std::f32::consts::FRAC_PI_2),
                    z,
                ));
            }
            points
        };
        let half = wide / 2.0;
        let stone = outline(half + 0.22, low - 0.2, low + tall + 0.3, 0.05);
        self.shape.face(&stone, Paint { tint: STONE.tint.map(|channel| channel * 0.95), ..STONE });
        let glass = outline(half, low, low + tall, 0.07);
        let uvs: Vec<_> = glass.iter().map(|p| [(p.x - x + half) / wide * 0.99, 1.0 - (p.y - low) / tall]).collect();
        let look = Paint { stuff: Stuff::Glass, tint: [0.75, 0.85, 1.0], extra: glow };
        self.shape.face_with(&glass, &uvs, Vec3::Z, look);
        self.block((x - 0.04, low, 0.07), (x + 0.04, low + tall - half, 0.10), STONE);
        for t in [0.33, 0.62] {
            let y = low + tall * t;
            self.block((x - half, y - 0.03, 0.07), (x + half, y + 0.03, 0.09), STONE);
        }
    }

    fn church(&mut self) {
        let eaves = self.house.eaves();
        let glow = if self.luck.likely(self.house.liveliness()) { 0.55 } else { 0.0 };
        for side in [Side::Front, Side::Back, Side::Left, Side::Right] {
            let long = self.plain_wall(side, eaves, &[]);
            self.block((0.0, -FOUNDATION, 0.0), (long, 0.7, 0.14), STONE);
            self.block((0.0, eaves - 0.35, 0.0), (long, eaves, 0.18), STONE);
            match side {
                Side::Front => {}
                Side::Back => self.lancet(long / 2.0, 2.4, 2.2, 5.2, glow),
                _ => {
                    // Contrafuertes, y una ventana entre cada par.
                    let bays = (long / 4.2).round() as usize;
                    for i in 0..=bays {
                        let x = (long * i as f32 / bays as f32).clamp(0.4, long - 0.4);
                        self.block((x - 0.4, -FOUNDATION, 0.0), (x + 0.4, 4.6, 1.0), STONE);
                        let p = Vec3::new;
                        let (a, b) = (x - 0.4, x + 0.4);
                        self.shape.face(&[p(a, 4.6, 1.0), p(b, 4.6, 1.0), p(b, 6.0, 0.5), p(a, 6.0, 0.5)], STONE);
                        self.block((a, 4.6, 0.0), (b, 7.0, 0.5), STONE);
                        if i < bays {
                            self.lancet(long * (i as f32 + 0.5) / bays as f32, 2.6, 1.25, 4.6, glow);
                        }
                    }
                }
            }
        }
        self.pitched_roof(eaves);
        self.tower();
    }

    fn tower(&mut self) {
        let Some((plan, tall)) = self.house.tower() else { return };
        let side = plan.half.x;
        let z = self.half.y - side;
        // Sobresale un poco del frente y de los costados del resto.
        let (body, side) = (self.style.wall, side + 0.25);
        for (turn, front) in [(0.0, true), (0.5, false), (1.0, false), (1.5, false)] {
            let turn = Quat::from_rotation_y(turn * std::f32::consts::PI);
            self.shape.at(Transform::from_xyz(0.0, 0.0, z + 0.25).with_rotation(turn) * Transform::from_xyz(-side, 0.0, side));
            wall(&mut self.shape, Vec2::new(2.0 * side, tall), &[], body);
            self.block((0.0, -FOUNDATION, 0.0), (2.0 * side, 0.8, 0.16), STONE);
            for y in [9.6, 15.2, tall - 0.5] {
                self.block((-0.12, y, 0.0), (2.0 * side + 0.12, y + 0.35, 0.16), STONE);
            }
            for x in [0.0, 2.0 * side - 0.8] {
                self.block((x, -FOUNDATION, 0.0), (x + 0.8, 14.2, 0.42), STONE);
            }
            // Las aberturas del campanario, con persianas.
            for x in [side - 1.15, side + 1.15] {
                self.lancet(x, 16.2, 1.1, 3.6, 0.0);
                for i in 0..7 {
                    let y = 16.35 + 0.4 * i as f32;
                    self.block((x - 0.52, y, 0.07), (x + 0.52, y + 0.12, 0.16), DARK_WOOD);
                }
            }
            if front {
                self.portal(side);
                self.lancet(side, 5.4, 1.6, 3.6, 0.4);
            }
            self.clock(Vec3::new(side, 12.6, 0.02), 1.05);
        }
        // Aguja de pizarra, con cuatro pináculos.
        self.shape.at(Transform::from_xyz(0.0, tall, z + 0.25));
        let r = (side + 0.35) * std::f32::consts::SQRT_2;
        let place = self.shape.place;
        self.shape.place = place * Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4));
        self.shape.lathe(Vec3::ZERO, &[(r, 0.0), (r * 0.62, 1.7)], 4, self.style.roof);
        self.shape.place = place;
        self.shape.lathe(Vec3::ZERO, &[(side * 0.98, 1.2), (0.08, 14.0), (0.0, 14.1)], 8, self.style.roof);
        self.block((-0.04, 14.0, -0.04), (0.04, 15.7, 0.04), IRONWORK);
        self.block((-0.42, 15.0, -0.04), (0.42, 15.09, 0.04), IRONWORK);
        for (x, z) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
            let at = Vec3::new(x * (side - 0.35), -0.1, z * (side - 0.35));
            self.block((at.x - 0.42, 0.0, at.z - 0.42), (at.x + 0.42, 1.3, at.z + 0.42), STONE);
            self.shape.lathe(at + Vec3::Y * 1.4, &[(0.55, 0.0), (0.0, 2.2)], 4, STONE);
        }
    }

    /// La puerta de la iglesia: arcos uno adentro del otro.
    fn portal(&mut self, middle: f32) {
        for (i, half) in [1.75, 1.5, 1.25].into_iter().enumerate() {
            let z = 0.30 - 0.09 * i as f32;
            let top = 3.3 + half * 0.9;
            let mut points = vec![Vec3::new(middle - half, 0.0, z), Vec3::new(middle + half, 0.0, z)];
            for t in [0.0, 0.35, 0.7, 1.0, -0.7, -0.35, 0.0] {
                let t: f32 = t;
                let side = if points.len() < 6 { 1.0 } else { -1.0 };
                let t = t.abs();
                points.push(Vec3::new(
                    middle + side * half * (1.0 - t * t),
                    3.3 + (top - 3.3) * f32::sin(t * std::f32::consts::FRAC_PI_2),
                    z,
                ));
            }
            let look = if i == 2 {
                paint(Stuff::Planks, [0.80, 0.55, 0.42])
            } else {
                Paint { tint: STONE.tint.map(|c| c * (1.0 - 0.12 * i as f32)), ..STONE }
            };
            // Cada arco va más adentro: se dibuja delante de la pared, del más grande al más chico.
            let front = 0.10 + 0.05 * i as f32;
            let points: Vec<_> = points.into_iter().map(|p| p.with_z(front)).collect();
            self.shape.face(&points, look);
        }
        self.block((middle - 0.03, 0.0, 0.20), (middle + 0.03, 4.2, 0.23), IRONWORK);
        for y in [0.9, 2.6] {
            self.block((middle - 1.1, y, 0.20), (middle - 0.1, y + 0.09, 0.22), IRONWORK);
            self.block((middle + 0.1, y, 0.20), (middle + 1.1, y + 0.09, 0.22), IRONWORK);
        }
        for step in 0..2 {
            let out = 1.5 - 0.5 * step as f32;
            self.block((middle - 2.3, -0.8, 0.0), (middle + 2.3, -0.12 + 0.12 * step as f32, out), STONE);
        }
    }
}
