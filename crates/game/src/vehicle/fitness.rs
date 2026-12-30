//! Cuánto rinde un tanque según sus averías. Lo calcula `damage::faults`; acá se usa para manejar, girar la torreta y tirar.

use bevy::prelude::*;

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Fitness {
    /// Orugas enteras: izquierda y derecha.
    pub tracks: [bool; 2],
    /// El motor gira.
    pub engine: bool,
    /// Fuerza que llega a las orugas, de 0 a 1. Con 0 no se mueve solo, pero frena.
    pub power: f32,
    /// Mano del que maneja, de 0 a 1.
    pub driving: f32,
    /// Velocidad con la que gira la torreta y con la que sube el cañón, de 0 a 1.
    pub traverse: f32,
    pub elevation: f32,
    /// Si se puede tirar con el cañón, y con la ametralladora.
    pub cannon: bool,
    pub coaxial: bool,
    /// Cuántas veces más se abren los tiros del cañón.
    pub spread: f32,
    /// Rapidez para cargar, de 0 a 1.
    pub loading: f32,
    /// La mira del artillero sirve.
    pub sight: bool,
}

impl Default for Fitness {
    fn default() -> Self {
        Self {
            tracks: [true; 2],
            engine: true,
            power: 1.0,
            driving: 1.0,
            traverse: 1.0,
            elevation: 1.0,
            cannon: true,
            coaxial: true,
            spread: 1.0,
            loading: 1.0,
            sight: true,
        }
    }
}
