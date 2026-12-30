//! Las carreteras que llegan de otros pueblos: salen de las puntas de las calles asfaltadas y siguen hasta mucho más allá del mapa.
//! Van con curvas amplias, buscando dónde se sube menos, y el terreno se empareja debajo.

use std::collections::HashMap;

use glam::{FloatExt, Vec2};

use super::{Town, plan};
use crate::{noise::fbm, smoothstep};

/// Hasta dónde llegan, medido desde el centro del mapa, en metros.
pub const REACH: f32 = 3000.0;
/// Metros entre curva y curva.
const STRIDE: f32 = 70.0;
/// Metros para cada lado sobre los que se promedia la altura: las lomas chicas se rellenan o se cortan.
const LEVELLED: f32 = 60.0;

/// Tramos de líneas, agrupados por cuadros para encontrar enseguida los que pasan cerca.
#[derive(Clone, Debug, Default)]
pub struct Web {
    lines: Vec<Vec<Vec2>>,
    cells: HashMap<(i32, i32), Vec<(u16, u16)>>,
}

impl Web {
    /// Lado de los cuadros.
    const PATCH: f32 = 24.0;
    /// Hasta qué distancia encuentra todo lo que haya, en metros.
    pub const SIGHT: f32 = 20.0;

    pub fn new(lines: Vec<Vec<Vec2>>) -> Self {
        let mut cells: HashMap<_, Vec<_>> = HashMap::new();
        for (line, points) in lines.iter().enumerate() {
            for (index, pair) in points.windows(2).enumerate() {
                let low = Self::cell(pair[0].min(pair[1]) - Self::SIGHT);
                let high = Self::cell(pair[0].max(pair[1]) + Self::SIGHT);
                for cell in (low.0..=high.0).flat_map(|x| (low.1..=high.1).map(move |y| (x, y))) {
                    cells.entry(cell).or_default().push((line as u16, index as u16));
                }
            }
        }
        Self { lines, cells }
    }

    fn cell(at: Vec2) -> (i32, i32) {
        let cell = (at / Self::PATCH).floor().as_ivec2();
        (cell.x, cell.y)
    }

    /// Lo que pasa cerca de un punto: qué línea, a cuántos metros, en qué tramo y en qué parte de él.
    pub fn near(&self, at: Vec2) -> impl Iterator<Item = (usize, f32, usize, f32)> + '_ {
        self.cells.get(&Self::cell(at)).into_iter().flatten().map(move |&(line, index)| {
            let (line, index) = (line as usize, index as usize);
            let (from, to) = (self.lines[line][index], self.lines[line][index + 1]);
            let way = to - from;
            let t = ((at - from).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
            (line, at.distance(from + way * t), index, t)
        })
    }
}

/// Las carreteras de un mapa.
#[derive(Clone, Debug, Default)]
pub struct Roads {
    web: Web,
    /// Altura de la calzada en cada punto.
    levels: Vec<Vec<f32>>,
}

impl Roads {
    /// Traza una carretera por cada salida del pueblo. `ground` es la altura del terreno, con el pueblo ya emparejado.
    pub fn new(town: &Town, ground: impl Fn(Vec2) -> f32) -> Self {
        let mut lines: Vec<Vec<Vec2>> = Vec::new();
        for (index, (start, way)) in plan::exits(town).into_iter().enumerate() {
            let mut nodes = vec![start, start + way * STRIDE];
            // Se van abriendo: cada una viene de un pueblo distinto.
            let outward = (start - town.center()).normalize_or(way);
            let aim = (way + outward).normalize_or(way);
            let mut ahead = way;
            for step in 0..200 {
                let here = nodes[nodes.len() - 1];
                if here.abs().max_element() > REACH {
                    break;
                }
                let wander = 1.5 * fbm(step as f32 * 0.21, index as f32 * 9.7, 2, town.seed.wrapping_add(0x40AD));
                let wish = Vec2::from_angle(wander).rotate(aim);
                let cost = |turn: f32| {
                    let next = Vec2::from_angle(turn).rotate(ahead);
                    let climb =
                        [0.5, 1.0, 2.0].map(|far| (ground(here + next * STRIDE * far) - ground(here)).abs() / STRIDE / far);
                    let steep = climb.into_iter().map(|slope| (slope - 0.02).max(0.0)).sum::<f32>();
                    let crowded = lines.iter().flatten().any(|other| other.distance(here + next * STRIDE) < 90.0);
                    next.angle_to(wish).abs() + 5.0 * steep + crowded as i32 as f32
                };
                let turns = [-0.34f32, -0.22, -0.11, 0.0, 0.11, 0.22, 0.34];
                let turn = turns.into_iter().min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(0.0);
                ahead = Vec2::from_angle(turn).rotate(ahead);
                nodes.push(here + ahead * STRIDE);
            }
            lines.push(plan::smooth(&nodes));
        }
        let levels = lines.iter().map(|line| level(line, &ground)).collect();
        Self { web: Web::new(lines), levels }
    }

    /// La línea media de cada una, desde el pueblo hacia afuera.
    pub fn lines(&self) -> &[Vec<Vec2>] {
        &self.web.lines
    }

    /// Metros hasta el borde de la más cercana; adentro es negativo. `None` si no hay ninguna cerca.
    pub fn distance(&self, at: Vec2) -> Option<f32> {
        self.web.near(at).map(|(_, away, ..)| away - plan::MAIN / 2.0).min_by(f32::total_cmp)
    }

    /// Altura que piden en un punto, y cuánto mandan ahí, de 0 a 1.
    pub fn level(&self, at: Vec2) -> Option<(f32, f32)> {
        let (line, away, index, t) = self.web.near(at).min_by(|a, b| a.1.total_cmp(&b.1))?;
        let levels = &self.levels[line];
        let start = self.web.lines[line][0].distance(at);
        let weight = 1.0 - smoothstep(plan::MAIN / 2.0 + 1.0, plan::MAIN / 2.0 + 13.0, away);
        Some((levels[index].lerp(levels[index + 1], t), weight * smoothstep(0.0, 40.0, start)))
    }
}

/// Altura de la calzada: la del terreno, sin las lomas chicas.
fn level(line: &[Vec2], ground: impl Fn(Vec2) -> f32) -> Vec<f32> {
    let natural: Vec<f32> = line.iter().map(|&at| ground(at)).collect();
    let step = plan::measure(line) / (line.len() - 1) as f32;
    let half = (LEVELLED / step) as usize;
    (0..line.len())
        .map(|i| {
            // Cerca del pueblo se promedia menos, así empalma con la calle.
            let half = half.min(i).min(line.len() - 1 - i);
            let window = &natural[i - half..=i + half];
            window.iter().sum::<f32>() / window.len() as f32
        })
        .collect()
}
