//! El trazado. Primero las calles, sobre una cuadrícula que se deforma; después las casas, recorriendo cada vereda y poniendo una al
//! lado de la otra donde entren; al final las tapias, los galpones de los patios y lo que hay en la calle.

use glam::Vec2;

use super::{
    Building, Chance, Cover, Fence, Footprint, Green, Layout, Masonry, Prop, Purpose, Roof, Street, Thing, Town, Trade,
    field::Field,
    roads::{Roads, Web},
};
use crate::{SIZE, noise::fbm};

/// Separación media entre calles, en metros.
const BLOCK: Vec2 = Vec2::new(66.0, 58.0);
/// Ancho de la calzada: la principal y las otras. Tienen que pasar dos tanques, o uno que gira.
pub const MAIN: f32 = 11.0;
const LANE: f32 = 8.2;
/// Entre la calzada y las casas.
const SIDEWALK: f32 = 1.7;
/// Paso a los patios: entra un Abrams, que mide 3,7 m de ancho.
const GATE: (f32, f32) = (6.6, 8.4);
/// Metros de cada carretera que se tratan como calle: la entrada al pueblo.
const WAY_IN: f32 = 130.0;
/// Manzanas por cada una que queda verde.
const PER_GREEN: f32 = 32.0;

/// Mitad de los lados del rectángulo en el que entran las calles.
pub fn extent(town: &Town) -> Vec2 {
    let (cols, rows) = town.streets;
    Vec2::new((cols - 1) as f32 * BLOCK.x, (rows - 1) as f32 * BLOCK.y) / 2.0
}

/// Mitad del lado del cuadrado, sin girar, en el que entra el pueblo girado.
pub fn span(town: &Town) -> f32 {
    let (turn, extent) = (Vec2::from_angle(town.turn.to_radians()), extent(town));
    [extent, extent * Vec2::new(1.0, -1.0)].map(|v| turn.rotate(v).abs().max_element()).into_iter().fold(0.0, f32::max)
}

/// Qué calles están asfaltadas y siguen como carreteras, en cada sentido. La primera de cada uno es la principal; un pueblo grande
/// tiene una más.
fn through(town: &Town) -> [Vec<usize>; 2] {
    let (cols, rows) = town.streets;
    let mut lines = [vec![(cols / 2) as usize], vec![(rows / 2) as usize]];
    if cols >= 9 {
        lines[0].push((cols / 5) as usize);
    } else if rows >= 9 {
        lines[1].push((rows / 5) as usize);
    }
    lines
}

/// Posición de cada calle a lo largo de un eje, con manzanas de distinto largo.
fn lines(count: u32, step: f32, chance: &mut Chance) -> Vec<f32> {
    let mut at = vec![0.0];
    for _ in 1..count {
        let last = at[at.len() - 1];
        at.push(last + step * chance.range(0.86, 1.14));
    }
    // El total siempre mide lo mismo.
    let (long, wanted) = (at[at.len() - 1], step * (count - 1) as f32);
    at.iter().map(|v| (v / long - 0.5) * wanted).collect()
}

/// Une puntos con una curva suave que pasa por todos.
pub fn smooth(nodes: &[Vec2]) -> Vec<Vec2> {
    let mut points = Vec::new();
    for i in 0..nodes.len() - 1 {
        let (a, b) = (nodes[i], nodes[i + 1]);
        let before = if i == 0 { a * 2.0 - b } else { nodes[i - 1] };
        let after = nodes.get(i + 2).copied().unwrap_or(b * 2.0 - a);
        let steps = (a.distance(b) / 5.0).ceil().max(1.0) as usize;
        for step in 0..steps {
            let t = step as f32 / steps as f32;
            let (m, n) = ((b - before) * 0.5, (after - a) * 0.5);
            let (t2, t3) = (t * t, t * t * t);
            points.push(a * (2.0 * t3 - 3.0 * t2 + 1.0) + m * (t3 - 2.0 * t2 + t) + b * (3.0 * t2 - 2.0 * t3) + n * (t3 - t2));
        }
    }
    points.extend(nodes.last());
    points
}

/// Un punto de una línea a tantos metros del principio, y hacia dónde va ahí.
fn along(points: &[Vec2], mut reach: f32) -> (Vec2, Vec2) {
    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);
        let way = (pair[1] - pair[0]).normalize_or(Vec2::X);
        if reach <= length {
            return (pair[0] + way * reach, way);
        }
        reach -= length;
    }
    let last = points.len() - 1;
    let way = (points[last] - points[last - 1]).normalize_or(Vec2::X);
    (points[last] + way * reach, way)
}

pub fn measure(points: &[Vec2]) -> f32 {
    points.windows(2).map(|pair| pair[0].distance(pair[1])).sum()
}

/// Distancia de un punto a una línea quebrada.
pub fn distance(points: &[Vec2], at: Vec2) -> f32 {
    let to = |pair: &[Vec2]| {
        let way = pair[1] - pair[0];
        let t = ((at - pair[0]).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
        at.distance_squared(pair[0] + way * t)
    };
    points.windows(2).map(to).fold(f32::INFINITY, f32::min).sqrt()
}

/// Si un punto está dentro de un cuadrilátero, a más de `margin` metros de sus lados.
pub fn within(corners: &[Vec2; 4], at: Vec2, margin: f32) -> bool {
    let side = |i: usize| {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        (b - a).normalize_or(Vec2::X).perp_dot(at - a)
    };
    let sides: [f32; 4] = std::array::from_fn(side);
    sides.iter().all(|&d| d > margin) || sides.iter().all(|&d| d < -margin)
}

struct Planner {
    town: Town,
    chance: Chance,
    streets: Vec<Street>,
    web: Web,
    square: [Vec2; 4],
    greens: Vec<Green>,
    plaza: Vec2,
    buildings: Vec<Building>,
    plans: Vec<Footprint>,
    fences: Vec<Fence>,
    props: Vec<Prop>,
    /// Los negocios se reparten sin repetir hasta que se usaron todos.
    trades: Vec<Trade>,
}

/// Lo que se decide de una casa antes de saber si entra.
struct Lot {
    purpose: Purpose,
    width: f32,
    depth: f32,
    /// Jardín de adelante.
    setback: f32,
    /// Lugar que queda hasta la siguiente.
    gap: f32,
}

/// Las esquinas de todas las calles.
struct Trace {
    /// Por columna y fila.
    nodes: Vec<Vec<Vec2>>,
}

impl Trace {
    fn new(town: &Town, chance: &mut Chance) -> Self {
        let (cols, rows) = town.streets;
        let (us, vs) = (lines(cols, BLOCK.x, chance), lines(rows, BLOCK.y, chance));
        let turn = Vec2::from_angle(town.turn.to_radians());
        let wave = town.seed.wrapping_mul(131);
        let mut node = |u: f32, v: f32| {
            // Una deformación amplia, que tuerce las calles sin que se crucen, y un corrimiento propio de cada esquina.
            let local = Vec2::new(u, v);
            let shake = Vec2::new(chance.range(-1.0, 1.0), chance.range(-1.0, 1.0));
            let bend = |salt: u32| fbm(u / 150.0, v / 150.0, 2, wave + salt);
            town.center() + turn.rotate(local + (Vec2::new(bend(0), bend(50)) * 34.0 + shake * 5.0) * town.winding)
        };
        Self { nodes: us.iter().map(|&u| vs.iter().map(|&v| node(u, v)).collect()).collect() }
    }

    fn column(&self, i: usize) -> Vec<Vec2> {
        self.nodes[i].clone()
    }

    fn row(&self, j: usize) -> Vec<Vec2> {
        self.nodes.iter().map(|column| column[j]).collect()
    }

    /// Las cuatro esquinas de una manzana.
    fn block(&self, i: usize, j: usize) -> [Vec2; 4] {
        [self.nodes[i][j], self.nodes[i + 1][j], self.nodes[i + 1][j + 1], self.nodes[i][j + 1]]
    }

    /// Las dos puntas de una calle que sigue, y hacia dónde.
    fn ends(line: &[Vec2]) -> [(Vec2, Vec2); 2] {
        let last = line.len() - 1;
        let end = |at: usize, before: usize| (line[at], (line[at] - line[before]).normalize_or(Vec2::X));
        [end(0, 1), end(last, last - 1)]
    }
}

fn dice(town: &Town) -> Chance {
    Chance::new(town.seed.wrapping_mul(7919).wrapping_add(0x70E))
}

/// De dónde salen las carreteras y hacia qué lado: dos puntas por cada calle que cruza el pueblo.
pub fn exits(town: &Town) -> Vec<(Vec2, Vec2)> {
    let trace = Trace::new(town, &mut dice(town));
    let [cols, rows] = through(town);
    let lines = cols.into_iter().map(|i| trace.column(i)).chain(rows.into_iter().map(|j| trace.row(j)));
    lines.flat_map(|line| Trace::ends(&line)).collect()
}

/// Elige las manzanas que quedan verdes: separadas entre ellas, lejos de la plaza y, si se puede, no en el borde.
fn greens(town: &Town, trace: &Trace, square: (usize, usize), chance: &mut Chance) -> Vec<Green> {
    let (cols, rows) = (town.streets.0 as usize - 1, town.streets.1 as usize - 1);
    let wanted = if cols * rows < 20 { 0 } else { ((cols * rows) as f32 / PER_GREEN).round().max(1.0) as usize };
    let edge = |count: usize| if count > 4 { 1..count - 1 } else { 0..count };
    let mut taken = vec![square];
    for apart in [3, 2] {
        for _ in 0..80 {
            let place =
                |range: std::ops::Range<usize>, roll: f32| range.start + (roll * range.len() as f32) as usize % range.len();
            let block = (place(edge(cols), chance.roll()), place(edge(rows), chance.roll()));
            let away = |other: &(usize, usize)| block.0.abs_diff(other.0).max(block.1.abs_diff(other.1));
            if taken.len() <= wanted && taken.iter().all(|other| away(other) >= apart) {
                taken.push(block);
            }
        }
    }
    let count = taken.len().max(2) - 1;
    let green = |(k, &(i, j)): (usize, &(usize, usize))| {
        // De casi todo pasto a casi todo barro, para que haya de las dos.
        let mud = 0.27 + 0.42 * (k as f32 + chance.roll()) / count as f32;
        Green { corners: trace.block(i, j), mud }
    };
    taken[1..].iter().enumerate().map(green).collect()
}

pub fn draw(town: Town, roads: &Roads) -> Layout {
    let mut chance = dice(&town);
    let trace = Trace::new(&town, &mut chance);
    let (cols, rows) = (town.streets.0 as usize, town.streets.1 as usize);
    let [main_cols, main_rows] = through(&town);
    let mut streets = Vec::new();
    let mut highways = roads.lines().iter();
    // Las asfaltadas cruzan el pueblo de lado a lado y empalman con las carreteras, en el mismo orden que en `exits`.
    let mut lay = |nodes: Vec<Vec2>, main: bool| {
        let mut points = smooth(&nodes);
        if main {
            for _ in 0..2 {
                points.reverse();
                let road = highways.next().map_or(&[][..], |line| &line[1..]);
                points.extend(road.iter().take((WAY_IN / 5.0) as usize));
            }
        }
        streets.push(Street { points, width: if main { MAIN } else { LANE }, paved: main });
    };
    main_cols.iter().for_each(|&i| lay(trace.column(i), true));
    main_rows.iter().for_each(|&j| lay(trace.row(j), true));
    (0..cols).filter(|i| !main_cols.contains(i)).for_each(|i| lay(trace.column(i), false));
    (0..rows).filter(|j| !main_rows.contains(j)).for_each(|j| lay(trace.row(j), false));
    // La plaza ocupa la manzana que queda antes del cruce de las dos principales.
    let block = (main_cols[0] - 1, main_rows[0] - 1);
    let square = trace.block(block.0, block.1);
    let greens = greens(&town, &trace, block, &mut chance);
    let plaza = square.iter().sum::<Vec2>() / 4.0;

    let mut planner = Planner {
        town,
        chance,
        web: Web::new(streets.iter().map(|street: &Street| street.points.clone()).collect()),
        streets,
        square,
        greens,
        plaza,
        buildings: Vec::new(),
        plans: Vec::new(),
        fences: Vec::new(),
        props: Vec::new(),
        trades: Vec::new(),
    };
    planner.monuments();
    planner.houses();
    planner.join();
    planner.fences();
    planner.yards();
    let field = Field::new(&planner.town, &planner.streets, roads, &planner.square, &planner.buildings, &planner.fences);
    planner.furnish(&field);
    planner.avenues(roads, &field);
    let field = field.with_props(&planner.props);
    let Planner { streets, greens, buildings, fences, props, .. } = planner;
    Layout { town, streets, square, greens, buildings, fences, props, field }
}

impl Planner {
    /// 1 en la plaza y 0 en las afueras.
    fn centrality(&self, at: Vec2) -> f32 {
        1.0 - (at.distance(self.plaza) / (0.95 * extent(&self.town).max_element().max(90.0))).min(1.0)
    }

    /// Si un edificio entra: sin pisar la calle, la plaza ni otro edificio.
    fn fits(&self, plan: &Footprint, slack: f32, on_square: bool) -> bool {
        // Se miran puntos cada un par de metros por todo el borde.
        let corners = plan.corners();
        let clear_of_streets = || {
            (0..4).all(|side| {
                let (a, b) = (corners[side], corners[(side + 1) % 4]);
                let steps = (a.distance(b) / 2.0).ceil() as usize;
                (0..steps).all(|step| self.off_street(a.lerp(b, step as f32 / steps as f32)) > SIDEWALK - 0.35)
            })
        };
        (on_square || !within(&self.square, plan.at, 2.0))
            && !self.greens.iter().any(|green| within(&green.corners, plan.at, 2.0))
            && clear_of_streets()
            && self
                .plans
                .iter()
                .all(|other| plan.at.distance(other.at) > plan.radius() + other.radius() || plan.overlap(other) < slack)
    }

    /// Metros hasta el borde de la calzada más cercana, o muchos si no hay ninguna cerca.
    fn off_street(&self, at: Vec2) -> f32 {
        let edges = self.web.near(at).map(|(line, away, ..)| away - self.streets[line].width / 2.0);
        edges.fold(Web::SIGHT, f32::min)
    }

    fn build(&mut self, purpose: Purpose, plan: Footprint, front: Vec2) {
        let building = self.style(purpose, plan, front);
        self.buildings.push(building);
        self.plans.push(plan);
    }

    /// De qué está hecha, según lo que es y dónde está.
    fn style(&mut self, purpose: Purpose, plan: Footprint, front: Vec2) -> Building {
        let center = self.centrality(plan.at);
        let chance = &mut self.chance;
        use {Cover as C, Masonry as M, Roof as R};
        let slate = if chance.likely(0.35 + 0.4 * center) { C::Slate } else { chance.pick(&[C::Tile, C::Tile, C::MossyTile]) };
        let (floors, masonry, roof, cover, pitch) = match purpose {
            Purpose::House | Purpose::Shop(_) => {
                let floors = if chance.likely(0.25 + 0.6 * center) { 3 } else { 2 };
                let floors = if purpose == Purpose::Shop(Trade::Hotel) { 3 } else { floors };
                let masonry = chance.pick(&[
                    M::Plaster,
                    M::Plaster,
                    M::Plaster,
                    M::OldPlaster,
                    M::OldPlaster,
                    M::Ashlar,
                    M::Rubble,
                    M::Brick,
                    M::Timber,
                    M::Timber,
                ]);
                let roof = if plan.half.x < 3.9 && chance.likely(0.5) { R::GableFront } else { R::Gable };
                (floors, masonry, roof, slate, chance.range(0.85, 1.15))
            }
            Purpose::Cottage => {
                let masonry = chance.pick(&[M::Rubble, M::Rubble, M::OldPlaster, M::Plaster, M::Timber, M::Brick]);
                let cover = chance.pick(&[C::Tile, C::MossyTile, C::MossyTile, C::Slate]);
                (1 + chance.likely(0.35) as u32, masonry, R::Gable, cover, chance.range(0.9, 1.2))
            }
            Purpose::Barn => {
                let masonry = chance.pick(&[M::Rubble, M::Rubble, M::Planks, M::Timber]);
                let roof = chance.pick(&[R::Gable, R::GableFront]);
                (1, masonry, roof, chance.pick(&[C::MossyTile, C::Tile, C::Iron]), chance.range(0.8, 1.05))
            }
            Purpose::Store(_) => {
                (1, chance.pick(&[M::Brick, M::Brick, M::Rubble]), R::GableFront, C::Iron, chance.range(0.42, 0.55))
            }
            Purpose::Shed => {
                (1, chance.pick(&[M::Planks, M::Planks, M::Rubble]), R::Gable, chance.pick(&[C::Iron, C::MossyTile]), 0.6)
            }
            Purpose::TownHall => (2, M::Ashlar, R::Hip, C::Slate, 1.05),
            Purpose::Church => (1, M::Ashlar, R::GableFront, C::Slate, 1.35),
        };
        Building {
            purpose,
            at: plan.at,
            front,
            width: 2.0 * plan.half.x,
            depth: 2.0 * plan.half.y,
            floors,
            masonry,
            roof,
            cover,
            pitch,
            joined: [false; 2],
            seed: chance.seed(),
        }
    }

    /// La iglesia en la plaza y la municipalidad del otro lado de la calle.
    fn monuments(&mut self) {
        let [a, b, c, d] = self.square;
        // La iglesia va contra uno de los lados cortos y mira hacia el centro de la plaza.
        let ends = [(a, b, c, d), (c, d, a, b)];
        let (p, q, r, s) = ends[self.chance.likely(0.5) as usize];
        let (near, far) = ((p + q) / 2.0, (r + s) / 2.0);
        let front = (far - near).normalize_or(Vec2::Y);
        for (width, depth) in [(12.0, 27.0), (11.0, 24.0), (10.0, 21.0)] {
            let at = near + front * (MAIN / 2.0 + SIDEWALK + 1.5 + depth / 2.0);
            let plan = Footprint { at, half: Vec2::new(width, depth) / 2.0, along: Vec2::new(front.y, -front.x) };
            if self.fits(&plan, 0.0, true) {
                self.build(Purpose::Church, plan, front);
                break;
            }
        }
        // La fuente, en el espacio que queda libre.
        let at = near.lerp(far, 0.72);
        self.props.push(Prop { thing: Thing::Fountain, at, front, size: 1.0, seed: 1 });
        // La municipalidad, sobre la vereda de enfrente a la plaza.
        let sides = [(a, b), (b, c), (c, d), (d, a)];
        let first = (self.chance.roll() * 4.0) as usize;
        for turn in 0..8 {
            let (from, to) = sides[(first + turn) % 4];
            let middle = from.lerp(to, if turn < 4 { 0.5 } else { 0.35 });
            let front = (self.plaza - middle).normalize_or(Vec2::Y);
            let side = (to - from).normalize_or(Vec2::X);
            let front = if side.perp().dot(front) > 0.0 { side.perp() } else { -side.perp() };
            let depth = 11.5;
            for push in [0.0, 2.0, 4.0] {
                let at = middle - front * (MAIN / 2.0 + SIDEWALK + 0.6 + push + depth / 2.0);
                let plan = Footprint { at, half: Vec2::new(17.0, depth) / 2.0, along: Vec2::new(front.y, -front.x) };
                if self.fits(&plan, 0.0, false) {
                    return self.build(Purpose::TownHall, plan, front);
                }
            }
        }
    }

    fn trade(&mut self) -> Trade {
        if self.trades.is_empty() {
            // Del último al primero: los que no pueden faltar quedan al final de la lista.
            let mut trades: Vec<_> =
                Trade::ALL.into_iter().filter(|trade| !matches!(trade, Trade::Garage | Trade::Depot)).collect();
            for i in (1..trades.len()).rev() {
                trades.swap(i, (self.chance.roll() * (i + 1) as f32) as usize % (i + 1));
            }
            self.trades = trades;
        }
        self.trades.pop().unwrap_or(Trade::Cafe)
    }

    /// Qué se construye en este lugar.
    fn lot(&mut self, center: f32, paved: bool) -> Lot {
        let shops = if paved { 0.35 + 0.6 * center } else { (1.3 * center - 0.55).max(0.0) };
        let roll = self.chance.roll();
        let chance = &mut self.chance;
        if center > 0.34 || (paved && center > 0.2) {
            let purpose = if roll < shops { Purpose::Shop(Trade::Cafe) } else { Purpose::House };
            let wide = if roll < shops { (7.0, 11.0) } else { (6.0, 9.5) };
            let gap = if chance.likely(0.17) { chance.range(GATE.0, GATE.1) } else { 0.0 };
            return Lot { purpose, width: chance.range(wide.0, wide.1), depth: chance.range(8.5, 11.0), setback: 0.0, gap };
        }
        let gap = if chance.likely(0.3) { 0.0 } else { chance.range(GATE.0, 13.0) };
        match chance.roll() {
            kind if kind < 0.12 => {
                let trade = if chance.likely(0.4) { Trade::Garage } else { Trade::Depot };
                Lot {
                    purpose: Purpose::Store(trade),
                    width: chance.range(11.0, 15.0),
                    depth: chance.range(15.0, 20.0),
                    setback: chance.range(0.5, 2.5),
                    gap: chance.range(GATE.0, 12.0),
                }
            }
            kind if kind < 0.28 => Lot {
                purpose: Purpose::Barn,
                width: chance.range(9.0, 14.0),
                depth: chance.range(8.0, 11.0),
                setback: chance.range(1.0, 5.0),
                gap: chance.range(GATE.0, 12.0),
            },
            kind if kind < 0.45 => {
                Lot { purpose: Purpose::House, width: chance.range(7.0, 10.0), depth: chance.range(8.0, 10.0), setback: 0.3, gap }
            }
            _ => Lot {
                purpose: Purpose::Cottage,
                width: chance.range(8.0, 13.0),
                depth: chance.range(6.5, 8.5),
                setback: chance.range(0.4, 4.0),
                gap,
            },
        }
    }

    /// Recorre las dos veredas de cada calle. Primero las del centro, así se quedan con las esquinas.
    fn houses(&mut self) {
        let mut order: Vec<usize> = (0..self.streets.len()).collect();
        order.sort_by(|&a, &b| {
            let rank = |i: usize| {
                let street = &self.streets[i];
                distance(&street.points, self.plaza) + if street.paved { 0.0 } else { 1000.0 }
            };
            rank(a).total_cmp(&rank(b))
        });
        let extent = extent(&self.town);
        let turn = Vec2::from_angle(-self.town.turn.to_radians());
        for index in order {
            let Street { points, width: road, paved } = self.streets[index].clone();
            let length = measure(&points);
            for side in [1.0, -1.0] {
                let mut reach = 2.0;
                while reach < length - 4.0 {
                    let here = along(&points, reach).0;
                    let local = turn.rotate(here - self.town.center());
                    // Sobre la ruta que sale hay algunas casas más, y después ninguna.
                    if (local.abs() - extent).max_element() > 34.0 {
                        reach += 5.0;
                        continue;
                    }
                    let center = self.centrality(here);
                    let lot = self.lot(center, paved);
                    let mut placed = None;
                    for shrink in [1.0, 0.84, 0.7] {
                        let width = lot.width * shrink;
                        if width < 5.4 {
                            break;
                        }
                        let (from, to) = (along(&points, reach).0, along(&points, reach + width).0);
                        let way = (to - from).normalize_or(Vec2::X);
                        let away = way.perp() * side;
                        let at = (from + to) / 2.0 + away * (road / 2.0 + SIDEWALK + lot.setback + lot.depth / 2.0);
                        let plan = Footprint { at, half: Vec2::new(width, lot.depth) / 2.0, along: Vec2::new(-away.y, away.x) };
                        if self.fits(&plan, 0.45, false) {
                            placed = Some((plan, -away, width));
                            break;
                        }
                    }
                    let Some((plan, front, width)) = placed else {
                        reach += 1.5;
                        continue;
                    };
                    let purpose = match lot.purpose {
                        Purpose::Shop(_) => Purpose::Shop(self.trade()),
                        purpose => purpose,
                    };
                    self.build(purpose, plan, front);
                    // Se encima unos centímetros con la siguiente: en las curvas, si no, quedaría una rendija.
                    reach += width - 0.12 + lot.gap;
                }
            }
        }
    }

    /// Marca qué casas comparten una pared, para no ponerles ventanas de ese lado.
    fn join(&mut self) {
        for i in 0..self.buildings.len() {
            let house = &self.buildings[i];
            let plan = self.plans[i];
            let touches = |side: f32| {
                [-0.55, 0.0, 0.55]
                    .iter()
                    .filter(|&&t| {
                        let at = plan.world(Vec2::new(side * (plan.half.x + 0.7), t * plan.half.y));
                        self.plans.iter().enumerate().any(|(j, other)| j != i && other.distance(at) < 0.0)
                    })
                    .count()
                    >= 2
            };
            let joined = if matches!(house.purpose, Purpose::Church) { [false; 2] } else { [touches(-1.0), touches(1.0)] };
            self.buildings[i].joined = joined;
        }
    }

    /// Tapias entre casas vecinas de la misma vereda. Dejan un paso ancho hacia el patio.
    fn fences(&mut self) {
        let count = self.buildings.len();
        for i in 0..count {
            let (house, plan) = (self.buildings[i].clone(), self.plans[i]);
            if house.joined[1] || matches!(house.purpose, Purpose::Church) {
                continue;
            }
            // El frente de la casa de al lado, si está cerca y mira para el mismo lado.
            let corner = plan.world(Vec2::new(plan.half.x, plan.half.y));
            let next = (0..count).filter(|&j| j != i && self.buildings[j].front.dot(house.front) > 0.8).filter_map(|j| {
                let other = self.plans[j];
                let near = other.world(Vec2::new(-other.half.x, other.half.y));
                let way = near - corner;
                (way.dot(plan.along) > 0.4 && way.length() < 26.0 && way.dot(house.front).abs() < 0.6 * way.length() + 1.0)
                    .then_some((way.length(), near))
            });
            let Some((gap, near)) = next.min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
            let way = (near - corner) / gap;
            // La altura cambia poco de una tapia a la otra: las dos partes de un portón son iguales.
            let height = self.chance.range(1.3, 2.2);
            let sink = -house.front * 0.5;
            if gap < 3.6 {
                self.fence(corner + sink, near + sink, height);
            } else if gap > GATE.1 + 1.5 {
                let gate = self.chance.range(GATE.0, GATE.1);
                let left = (gap - gate) * self.chance.pick(&[0.0, 0.5, 1.0]);
                self.fence(corner + sink, corner + way * left + sink, height);
                self.fence(corner + way * (left + gate) + sink, near + sink, height);
            }
        }
    }

    fn fence(&mut self, from: Vec2, to: Vec2, height: f32) {
        let fence = Fence { from, to, height };
        let length = from.distance(to);
        let crosses = (0..=8).any(|i| self.off_street(from.lerp(to, i as f32 / 8.0)) < 0.6);
        if length > 1.0 && !crosses {
            self.fences.push(fence);
        }
    }

    /// Galpones y cobertizos en el fondo de los terrenos.
    fn yards(&mut self) {
        for i in 0..self.buildings.len() {
            let (house, plan) = (self.buildings[i].clone(), self.plans[i]);
            let rural = matches!(house.purpose, Purpose::Cottage | Purpose::Barn | Purpose::House);
            if !rural || !self.chance.likely(0.4 - 0.2 * self.centrality(plan.at)) {
                continue;
            }
            let half = Vec2::new(self.chance.range(4.5, 7.5), self.chance.range(3.4, 4.6)) / 2.0;
            // De costado o de frente a la casa, dejando lugar para pasar.
            let back = -plan.half.y - self.chance.range(7.5, 11.0) - half.x;
            let at = plan.world(Vec2::new(self.chance.range(-0.6, 0.6) * plan.half.x, back));
            let front = if self.chance.likely(0.5) { house.front } else { house.front.perp() };
            let shed = Footprint { at, half, along: Vec2::new(front.y, -front.x) };
            // Con lugar de sobra alrededor: por ahí tiene que poder andar un tanque.
            let roomy = Footprint { half: half + 6.2, ..shed };
            let free = self
                .plans
                .iter()
                .enumerate()
                .all(|(j, other)| roomy.overlap(other) < 0.0 || (j == i && shed.overlap(other) < -7.0));
            if free && self.fits(&shed, 0.0, false) {
                self.build(Purpose::Shed, shed, front);
            }
        }
    }

    /// Las carreteras llegan entre filas de álamos, que a la distancia se cortan y vuelven a aparecer.
    fn avenues(&mut self, roads: &Roads, field: &Field) {
        let mut chance = Chance::new(self.town.seed.wrapping_mul(53).wrapping_add(0xA1A));
        for (index, line) in roads.lines().iter().enumerate() {
            let length = measure(line);
            let mut reach = 26.0;
            while reach < length {
                let (at, way) = along(line, reach);
                if at.abs().max_element() > SIZE / 2.0 {
                    break;
                }
                let patch = fbm(reach / 230.0, index as f32 * 7.3, 2, self.town.seed.wrapping_add(90));
                if reach < 150.0 || patch > 0.04 {
                    for away in [way.perp(), -way.perp()] {
                        let spot = at + away * (MAIN / 2.0 + 3.4);
                        if chance.likely(0.92) && field.room(spot) > 2.4 && roads.distance(spot).is_none_or(|edge| edge > 2.5) {
                            let size = chance.range(0.85, 1.15);
                            self.props.push(Prop { thing: Thing::Tree, at: spot, front: away, size, seed: chance.seed() });
                        }
                    }
                }
                reach += chance.range(12.5, 15.5);
            }
        }
    }

    /// Faroles, árboles, bancos, barriles y cajones.
    fn furnish(&mut self, field: &Field) {
        let mut chance = Chance::new(self.town.seed.wrapping_mul(31).wrapping_add(0xFA5));
        let extent = extent(&self.town);
        let turn = Vec2::from_angle(-self.town.turn.to_radians());
        let mut props = std::mem::take(&mut self.props);
        let mut put = |thing: Thing, at: Vec2, front: Vec2, size: f32, chance: &mut Chance| {
            // Nada adentro de una pared ni encima de otra cosa.
            let need = match thing {
                Thing::Tree => 2.4,
                Thing::Hay => 2.2,
                _ => 0.55,
            };
            // Las manzanas verdes quedan vacías; los faroles van en la vereda.
            if thing != Thing::Lamp && self.greens.iter().any(|green| within(&green.corners, at, 0.0)) {
                return;
            }
            let apart = if thing == Thing::Tree { 5.0 } else { 0.9 };
            if field.room(at) > need && props.iter().all(|other: &Prop| other.at.distance(at) > apart) {
                props.push(Prop { thing, at, front, size, seed: chance.seed() });
            }
        };
        for street in &self.streets {
            let length = measure(&street.points);
            let step = if street.paved { 23.0 } else { 37.0 };
            let mut reach = chance.range(4.0, 14.0);
            let mut side = 1.0;
            while reach < length {
                let (at, way) = along(&street.points, reach);
                let outside = (turn.rotate(at - self.town.center()).abs() - extent).max_element();
                let away = way.perp() * side;
                let edge = street.width / 2.0;
                let post = at + away * (edge + 0.7);
                if outside < 14.0 && self.off_street(post) > 0.0 {
                    put(Thing::Lamp, post, -away, 1.0, &mut chance);
                }
                side = -side;
                reach += step * chance.range(0.9, 1.1);
            }
        }
        // La plaza: árboles alrededor, bancos mirando al centro.
        let [a, b, c, d] = self.square;
        for (from, to) in [(a, b), (b, c), (c, d), (d, a)] {
            let count = (from.distance(to) / 11.0) as i32;
            for i in 1..count {
                let on = from.lerp(to, i as f32 / count as f32);
                let inward = (self.plaza - on).normalize_or(Vec2::Y);
                put(Thing::Tree, on + inward * (MAIN / 2.0 + 4.2), inward, chance.range(0.75, 0.95), &mut chance);
                let bench = on.lerp(from, 0.5 / i as f32) + inward * (MAIN / 2.0 + 5.4);
                if chance.likely(0.45) {
                    put(Thing::Bench, bench, inward, 1.0, &mut chance);
                }
            }
        }
        // Delante de los negocios y al lado de los galpones.
        for (house, plan) in self.buildings.iter().zip(&self.plans) {
            let front = house.front;
            let beside = |chance: &mut Chance| {
                plan.world(Vec2::new(chance.range(-0.92, 0.92) * plan.half.x, plan.half.y + chance.range(0.62, 0.8)))
            };
            match house.purpose {
                Purpose::Shop(Trade::Cafe | Trade::Hotel) => {
                    for i in 0..3 {
                        let across = (i as f32 - 1.0) * plan.half.x * 0.62;
                        put(Thing::Table, plan.world(Vec2::new(across, plan.half.y + 1.1)), front, 1.0, &mut chance);
                    }
                }
                Purpose::Shop(_) if chance.likely(0.6) => {
                    let thing = chance.pick(&[Thing::Crate, Thing::Barrel, Thing::Crate]);
                    for _ in 0..1 + (chance.roll() * 3.0) as i32 {
                        let at = beside(&mut chance);
                        put(thing, at, front, 1.0, &mut chance);
                    }
                }
                Purpose::Store(_) | Purpose::Barn | Purpose::Shed => {
                    let thing = chance.pick(&[Thing::Crate, Thing::Barrel]);
                    for _ in 0..2 + (chance.roll() * 4.0) as i32 {
                        let side = if chance.likely(0.5) { 1.0 } else { -1.0 };
                        let at = Vec2::new(side * (plan.half.x + chance.range(0.6, 1.7)), chance.range(-0.8, 0.8) * plan.half.y);
                        put(thing, plan.world(at), front, 1.0, &mut chance);
                    }
                    if house.purpose != Purpose::Store(Trade::Garage) && chance.likely(0.5) {
                        let at = plan.world(Vec2::new(plan.half.x + 3.6, -plan.half.y * 0.4));
                        put(Thing::Hay, at, front, chance.range(0.8, 1.2), &mut chance);
                    }
                }
                _ => {}
            }
            // Un árbol en el patio, a veces.
            if chance.likely(0.42) {
                let at = plan.world(Vec2::new(chance.range(-1.0, 1.0) * plan.half.x, -plan.half.y - chance.range(4.0, 11.0)));
                if field.off_street(at) > 3.0 {
                    put(Thing::Tree, at, front, chance.range(0.6, 1.0), &mut chance);
                }
            }
        }
        // Huertas de frutales alrededor.
        for _ in 0..90 {
            let way = Vec2::from_angle(chance.range(0.0, std::f32::consts::TAU));
            let local = way * (extent + chance.range(26.0, 78.0));
            let at = self.town.center() + Vec2::from_angle(self.town.turn.to_radians()).rotate(local);
            if field.off_street(at) > 6.0 {
                put(Thing::Tree, at, way, chance.range(0.7, 1.15), &mut chance);
            }
        }
        self.props = props;
    }
}
