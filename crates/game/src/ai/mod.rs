//! Las tripulaciones enemigas. Cada una vigila (`watch`), apunta y tira (`gunner`) y maneja (`drive`), y lo hace mejor o peor según el
//! nivel que tiene en el mapa. Usan los mismos pedidos que el jugador: la misma torreta, la misma recarga y la misma balística.
//!
//! Ninguna hace trampa: lo que no ven no lo saben, y yerran porque calculan mal la distancia, la anticipación o la puntería.

mod drive;
mod gunner;
#[cfg(test)]
pub mod tests;
pub mod watch;

use bevy::prelude::*;
use map::Unit;

pub use drive::Patrol;
use gunner::Gunner;
pub use watch::{Lines, Lookout, eyes, landmarks};

use crate::{
    terrain::Terrain,
    vehicle::dynamics,
    weapons::{Armament, Dice, Fired, Impact, Shooting},
};

pub struct AiPlugin;

impl Plugin for AiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dice>()
            .add_message::<Fired>()
            .add_message::<Impact>()
            .add_systems(FixedUpdate, (watch::keep_watch, watch::pass_the_word, gunner::serve_guns).chain().before(Shooting))
            .add_systems(
                FixedUpdate,
                (drive::patrol.run_if(resource_exists::<Terrain>), drive::face_the_enemy)
                    .chain()
                    .after(gunner::serve_guns)
                    .before(dynamics::drive_tanks),
            );
    }
}

/// Le pone a un tanque enemigo sus armas y su tripulación. La inofensiva lleva la munición, que puede explotar, pero no hay quien tire.
pub fn man(tank: &mut EntityCommands, unit: &Unit) {
    match unit.skill.crew() {
        Some(crew) => tank.insert((Armament::manned(unit, crew), Lookout::new(crew), Gunner::new(crew))),
        None => tank.insert(Armament::of(unit)),
    };
}
