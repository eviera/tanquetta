//! Balística terminal: qué pasa cuando un proyectil pega en un tanque.
//!
//! No depende de Bevy ni del juego. Unidades SI, salvo los espesores, en milímetros. Los puntos y direcciones van en los
//! ejes del tanque: x a la derecha, y arriba, z hacia atrás, con el origen en el suelo.

mod condition;
mod penetrator;
mod plan;
mod strike;

pub use condition::{Condition, Event, Fate, HARMLESS};
pub use penetrator::Penetrator;
pub use plan::{Armor, Component, Face, Kind, Mount, Part, Plate, Side, Vent, Wear};
pub use strike::{Hit, Report, Turret, Verdict, strike};
