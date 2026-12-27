//! Rocas, piedras, arbustos y chumberas: qué hay en cada lugar del mapa. El juego las dibuja y el editor las marca.

use glam::Vec2;

use crate::{
    Ground, SIZE,
    noise::{fbm, hash},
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
}

#[derive(Clone, Copy, PartialEq)]
pub enum Growth {
    /// Piedra: se inclina con el suelo y se reparte por todos lados.
    Mineral,
    /// Hojas recortadas en la textura.
    Shrub,
    /// Crece en manchones tupidos, como los que rodeaban las chacras de Sidi Bou Zid, y falta en el resto.
    Cactus,
}

/// En los archivos y en el código se nombran por su lugar en esta lista.
pub const KINDS: [Kind; 6] = [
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
    },
];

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

/// Reparte una clase de roca o planta por todo el mapa. En los claros (centro y radio) no pone nada: ahí van los tanques.
pub fn sow(ground: &Ground, index: usize, clearings: &[(Vec2, f32)]) -> Vec<Sprout> {
    let (land, kind) = (ground.shape().land(), &KINDS[index]);
    let noise = |base: u32| base.wrapping_add(land.seed.wrapping_mul(1009));
    let seed = noise(7000 + 100 * index as u32);
    let plant = kind.growth != Growth::Mineral;
    let plenty = if plant { land.plants } else { land.rocks };
    let cells = (SIZE / kind.cell) as i32;
    let mut sprouts = Vec::new();
    for i in 0..cells {
        for j in 0..cells {
            let random = |salt| hash(i, j, seed.wrapping_add(salt));
            // Casi todas las celdas quedan vacías: se descartan antes de calcular los manchones.
            if random(2) > kind.density * plenty {
                continue;
            }
            let at = Vec2::new(i as f32 + random(0), j as f32 + random(1)) * kind.cell - SIZE / 2.0;
            // Se agrupan en manchones en vez de repartirse parejo.
            let patches = fbm(at.x / 75.0, at.y / 75.0, 3, noise(300 + index as u32));
            let clump = match kind.growth {
                Growth::Cactus => (patches * 6.0 - 1.9).clamp(0.0, 1.0),
                _ => (patches * 1.9 + 0.5).clamp(0.05, 1.0),
            };
            if random(2) > kind.density * plenty * clump || clearings.iter().any(|(c, r)| c.distance(at) < *r) {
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
