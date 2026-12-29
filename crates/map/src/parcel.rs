//! Las parcelas del campo: lotes irregulares, cada uno con su cultivo y con setos en los bordes, como el bocage de Normandía.

use glam::Vec2;

use crate::noise::{fbm, hash};

/// Lados medios de un lote, en metros.
const LOT: Vec2 = Vec2::new(172.0, 118.0);
/// Lotes que tienen seto en cada borde.
const HEDGED: f32 = 0.72;

/// El lote al que pertenece un punto.
#[derive(Clone, Copy, Debug)]
pub struct Parcel {
    /// Metros hasta el borde más cercano.
    pub edge: f32,
    /// Hay seto en ese borde, a esta altura.
    pub hedge: bool,
    /// Un número propio de cada lote, de 0 a 1: decide qué tiene sembrado.
    pub crop: f32,
}

pub fn parcel(at: Vec2, seed: u32) -> Parcel {
    let noise = |base: u32| base.wrapping_add(seed.wrapping_mul(1009));
    let bend = |base: u32| 46.0 * fbm(at.x / 260.0, at.y / 260.0, 2, noise(base));
    let turned = Vec2::from_angle(0.41 + 6.0 * hash(1, 5, noise(700))).rotate(at + Vec2::new(bend(710), bend(720))) / LOT;
    let row = turned.y.floor();
    // Las hileras no coinciden entre sí, como los ladrillos de una pared.
    let u = turned.x + hash(row as i32, 3, noise(730));
    let (col, across, along) = (u.floor(), u - u.floor(), turned.y - row);
    let sides = [
        (across * LOT.x, (0, col, row, along)),
        ((1.0 - across) * LOT.x, (0, col + 1.0, row, along)),
        (along * LOT.y, (1, col, row, across)),
        ((1.0 - along) * LOT.y, (1, col, row + 1.0, across)),
    ];
    let (edge, (axis, i, j, part)) = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
    let own = |salt: u32| hash(i as i32 * 2 + axis, j as i32, noise(740 + salt));
    // Cada seto tiene una tranquera por la que se pasa de un lote al otro.
    let gate = 0.2 + 0.6 * own(1);
    Parcel { edge, hedge: own(0) < HEDGED && (part - gate).abs() > 0.055, crop: hash(col as i32, row as i32, noise(750)) }
}
