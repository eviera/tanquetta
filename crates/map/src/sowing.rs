//! Rocas, piedras, arbustos y chumberas: qué hay en cada lugar del mapa. El juego las dibuja y el editor las marca.

use glam::Vec2;

use crate::{
    Climate, Ground, SIZE,
    noise::{fbm, hash},
    parcel,
    town::Thing,
};

/// Una clase de roca o de planta.
pub struct Kind {
    /// Prefijo de las piezas en los modelos y nombre de sus texturas.
    pub name: &'static str,
    pub variants: usize,
    /// Lado de la celda en la que puede aparecer uno, en metros.
    pub cell: f32,
    /// Probabilidad máxima por celda.
    pub density: f32,
    pub scale: (f32, f32),
    pub view_distance: f32,
    pub casts_shadow: bool,
    /// Si detiene a un tanque. Las piedras sueltas quedan bajo las orugas y los arbustos se aplastan.
    pub solid: bool,
    pub growth: Growth,
    /// En qué paisaje aparece.
    pub climate: Climate,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Growth {
    /// Piedra: se inclina con el suelo y se reparte por todos lados.
    Mineral,
    /// Hojas recortadas en la textura.
    Shrub,
    /// Árboles: algunos sueltos en el campo, más en los montecitos y en los setos. Un tanque los voltea.
    Tree,
    /// Arbustos tupidos en fila, en el borde de las parcelas.
    Hedge,
    /// Crece en manchones tupidos, como los que rodeaban las chacras de Sidi Bou Zid, y falta en el resto.
    Cactus,
}

/// En los archivos y en el código se nombran por su lugar en esta lista.
pub const KINDS: [Kind; 9] = [
    Kind {
        name: "boulder_a",
        variants: 1,
        cell: 38.0,
        density: 0.20,
        scale: (0.5, 1.5),
        view_distance: 1200.0,
        casts_shadow: true,
        solid: true,
        growth: Growth::Mineral,
        climate: Climate::Desert,
    },
    Kind {
        name: "boulder_b",
        variants: 1,
        cell: 21.0,
        density: 0.22,
        scale: (0.6, 2.2),
        view_distance: 700.0,
        casts_shadow: true,
        solid: true,
        growth: Growth::Mineral,
        climate: Climate::Desert,
    },
    Kind {
        name: "rock",
        variants: 2,
        cell: 9.0,
        density: 0.28,
        scale: (0.5, 1.7),
        view_distance: 260.0,
        casts_shadow: true,
        solid: true,
        growth: Growth::Mineral,
        climate: Climate::Desert,
    },
    Kind {
        name: "stone",
        variants: 5,
        cell: 3.2,
        density: 0.34,
        scale: (0.8, 2.2),
        view_distance: 70.0,
        casts_shadow: false,
        solid: false,
        growth: Growth::Mineral,
        climate: Climate::Desert,
    },
    Kind {
        name: "shrub",
        variants: 4,
        cell: 5.5,
        density: 0.50,
        scale: (0.30, 0.80),
        view_distance: 170.0,
        casts_shadow: true,
        solid: false,
        growth: Growth::Shrub,
        climate: Climate::Desert,
    },
    Kind {
        name: "cactus",
        variants: 4,
        cell: 5.0,
        density: 0.55,
        scale: (0.75, 1.35),
        view_distance: 600.0,
        casts_shadow: true,
        solid: false,
        growth: Growth::Cactus,
        climate: Climate::Desert,
    },
    Kind {
        name: "tree",
        variants: 3,
        cell: 11.0,
        density: 0.50,
        scale: (0.72, 1.30),
        view_distance: 1300.0,
        casts_shadow: true,
        solid: false,
        growth: Growth::Tree,
        climate: Climate::Countryside,
    },
    Kind {
        name: "hedge",
        variants: 3,
        cell: 2.3,
        density: 0.80,
        scale: (0.72, 1.12),
        view_distance: 900.0,
        casts_shadow: true,
        solid: false,
        growth: Growth::Hedge,
        climate: Climate::Countryside,
    },
    Kind {
        name: "bush",
        variants: 2,
        cell: 9.0,
        density: 0.30,
        scale: (0.55, 1.15),
        view_distance: 260.0,
        casts_shadow: true,
        solid: false,
        growth: Growth::Tree,
        climate: Climate::Countryside,
    },
];

impl Kind {
    /// Con tronco: se cae en vez de aplastarse.
    pub fn falls(&self) -> bool {
        self.name == "tree"
    }

    /// Si tapa la vista de los que buscan. Los arbustos secos del desierto son bajos y ralos.
    pub fn hides(&self) -> bool {
        matches!(self.growth, Growth::Cactus | Growth::Hedge)
    }
}

/// Una roca o una planta en su lugar.
pub struct Sprout {
    /// Lugar en `KINDS` y cuál de sus modelos usa.
    pub kind: usize,
    pub variant: usize,
    pub at: Vec2,
    /// Escala y giro, en radianes.
    pub size: f32,
    pub yaw: f32,
    /// Cuánto se hunde en la arena, en metros.
    pub sink: f32,
}

/// Medio ancho de la franja que ocupa un seto, en metros.
const HEDGE: f32 = 1.2;

/// Reparte una clase de roca o planta por todo el mapa. En los claros (centro y radio) no pone nada: ahí van los tanques.
pub fn sow(ground: &Ground, index: usize, clearings: &[(Vec2, f32)]) -> Vec<Sprout> {
    let (land, kind) = (ground.shape().land(), &KINDS[index]);
    let noise = |base: u32| base.wrapping_add(land.seed.wrapping_mul(1009));
    let seed = noise(7000 + 100 * index as u32);
    let plant = kind.growth != Growth::Mineral;
    let plenty = if plant { land.plants } else { land.rocks };
    let cells = (SIZE / kind.cell) as i32;
    let mut sprouts = Vec::new();
    // Los árboles del pueblo: las veredas de la ruta, la plaza, los patios y las huertas.
    if let Some(town) = ground.town().filter(|_| kind.falls()) {
        sprouts.extend(town.props.iter().filter(|prop| prop.thing == Thing::Tree).map(|prop| Sprout {
            kind: index,
            // Los finitos, como álamos, quedan para la ruta.
            variant: if town.inside(prop.at, 24.0) { prop.seed as usize % 2 } else { [0, 2, 2][prop.seed as usize % 3] },
            at: prop.at,
            size: prop.size,
            yaw: prop.seed as f32,
            sink: 0.0,
        }));
    }
    if kind.climate != land.climate {
        return sprouts;
    }
    // Los setos ocupan una franja angosta: se descartan de entrada los bloques de celdas que no tocan ninguna.
    const BLOCK: i32 = 6;
    let reach = BLOCK as f32 * kind.cell * 0.72 + HEDGE;
    let blocks = cells / BLOCK + 1;
    let middle = |i: i32| (i as f32 + 0.5) * BLOCK as f32 * kind.cell - SIZE / 2.0;
    let busy: Vec<bool> = (0..blocks * blocks)
        .map(|k| {
            kind.growth != Growth::Hedge || parcel(Vec2::new(middle(k / blocks), middle(k % blocks)), land.seed).edge < reach
        })
        .collect();
    for i in 0..cells {
        for j in 0..cells {
            if !busy[(i / BLOCK * blocks + j / BLOCK) as usize] {
                continue;
            }
            let random = |salt| hash(i, j, seed.wrapping_add(salt));
            // Casi todas las celdas quedan vacías: se descartan antes de calcular los manchones.
            if random(2) > kind.density * plenty {
                continue;
            }
            let at = Vec2::new(i as f32 + random(0), j as f32 + random(1)) * kind.cell - SIZE / 2.0;
            // Se agrupan en manchones en vez de repartirse parejo.
            let patches = fbm(at.x / 75.0, at.y / 75.0, 3, noise(300 + index as u32));
            let clump = match kind.growth {
                // El seto es la excepción: no va en manchones sino en fila.
                Growth::Hedge => {
                    let lot = parcel(at, land.seed);
                    (lot.hedge && lot.edge < HEDGE) as i32 as f32
                }
                Growth::Tree => {
                    let lot = parcel(at, land.seed);
                    let lined = if lot.hedge && lot.edge < 3.0 { 0.75 } else { 0.0 };
                    f32::max((patches * 7.0 - 2.4).clamp(0.0, 0.9), lined).max(0.012)
                }
                Growth::Cactus => (patches * 6.0 - 1.9).clamp(0.0, 1.0),
                _ => (patches * 1.9 + 0.5).clamp(0.05, 1.0),
            };
            if random(2) > kind.density * plenty * clump || clearings.iter().any(|(c, r)| c.distance(at) < *r) {
                continue;
            }
            // En el pueblo no crece nada por su cuenta, ni sobre los caminos que llegan.
            let near_road = ground.shape().roads().distance(at).is_some_and(|edge| edge < 3.0);
            if near_road || ground.town().is_some_and(|town| town.inside(at, 16.0) || town.spot(at).mud < 3.0) {
                continue;
            }
            let size = kind.scale.0 + (kind.scale.1 - kind.scale.0) * random(3).powi(2);
            sprouts.push(Sprout {
                kind: index,
                variant: (random(6) * kind.variants as f32) as usize % kind.variants,
                at,
                size,
                yaw: random(4) * std::f32::consts::TAU,
                // Semienterradas en la arena.
                sink: size * if plant { 0.05 } else { 0.03 + 0.12 * random(5) },
            });
        }
    }
    sprouts
}
