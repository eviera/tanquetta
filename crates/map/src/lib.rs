//! Mapas: forma del terreno, rocas y plantas, y tanques de cada bando. Lo comparten el juego y el editor, así lo que se ve en uno
//! es lo que se juega en el otro. No depende de Bevy.
//!
//! Ejes del mundo: +X este, +Y arriba, −Z norte, con el origen en el centro del mapa. En los archivos y en el editor, los rumbos
//! van en grados desde el norte y crecen hacia el este, como en una brújula.

pub mod chart;
mod crew;
mod ground;
mod land;
pub mod minimap;
pub mod noise;
mod parcel;
mod scene;
mod sheet;
pub mod sky;
mod sowing;
pub mod town;

pub use crew::{Crew, Skill};
pub use ground::{Ground, SAMPLES, SIZE, STEP};
pub use land::{Climate, Djebel, Land, Range, Shape, Summit, smoothstep};
pub use parcel::{Parcel, parcel};
pub use scene::{EDGE, Map, Motion, Problem, UNTITLED, Unit, Who, folder, saved, usual_file};
pub use sheet::{Load, Model, Sheet, Stowage};
pub use sky::{Moon, Sky};
pub use sowing::{Growth, KINDS, Kind, Sprout, sow};
pub use town::{Layout, Town};
