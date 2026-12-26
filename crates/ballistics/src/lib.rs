//! Balística exterior: el vuelo de un proyectil desde la boca del cañón.
//!
//! No depende de Bevy ni del juego. Todo en unidades SI, `f64` y determinista: el mismo tiro da siempre el mismo
//! resultado. Ejes del mundo: +X este, +Y arriba, −Z norte.

mod ammo;
mod drag;
mod environment;
mod flight;
mod table;

pub use ammo::{Kind, Round, Weapon};
pub use drag::drag_coefficient;
pub use environment::Environment;
pub use flight::{Shot, scatter};
pub use table::{FiringTable, Solution};
