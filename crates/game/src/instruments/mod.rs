//! El minimapa y el radar. Los dos abarcan lo mismo y se prenden y apagan por separado: lo elegido se recuerda. De entrada viene
//! prendido solo el radar.
//!
//! Son ayudas de juego, pedidas por Emi: ningún tanque de 1943 llevaba radar.

mod minimap;
mod radar;
mod scope;

use std::path::PathBuf;

pub use minimap::TOP as MINIMAP_TOP;
pub use radar::Reflector;

use bevy::prelude::*;
use common::prefs;

use crate::{
    binoculars::Eyepiece,
    controls::{Player, Switch},
    menu::Menu,
    terrain::Terrain,
};

/// Metros que abarcan los dos, medidos desde el tanque: en campo abierto, y adentro de un pueblo. A la escala del campo, una casa
/// mediría un punto.
pub const RANGE: f32 = 800.0;
pub const TOWN_RANGE: f32 = 200.0;
/// Metros que hay que alejarse de las últimas casas para volver a la escala del campo: así no cambia a cada rato en el borde.
const LEAVING: f32 = 45.0;

/// Lo que abarcan ahora.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Reach(pub f32);

impl Default for Reach {
    fn default() -> Self {
        Self(RANGE)
    }
}

/// Cómo se recuerda que el minimapa está prendido. Antes venía prendido y se anotaba «mapa»: esa palabra ya no cuenta, para que a quien
/// jugaba con aquello también le arranque apagado.
const MAP: &str = "minimapa";

/// Cuáles están prendidos.
#[derive(Resource, Debug)]
struct Instruments {
    map: bool,
    radar: bool,
    /// Dónde se recuerda. Las capturas no lo leen ni lo guardan.
    file: Option<PathBuf>,
}

impl Instruments {
    fn new(file: Option<PathBuf>) -> Self {
        let saved = prefs::read(file.as_deref());
        let on = |name: &str, usual: bool| saved.as_ref().map_or(usual, |text| text.split_whitespace().any(|word| word == name));
        Self { map: on(MAP, false), radar: on("radar", true), file }
    }

    fn flip(&mut self, switch: Switch) {
        let on = match switch {
            Switch::Map => &mut self.map,
            Switch::Radar => &mut self.radar,
        };
        *on = !*on;
        let names: Vec<_> =
            [(MAP, self.map), ("radar", self.radar)].iter().filter(|(_, on)| *on).map(|(name, _)| *name).collect();
        let text = if names.is_empty() { "ninguno".into() } else { names.join(" ") };
        if let Err(error) = prefs::write(self.file.as_deref(), &text) {
            warn!("{error}");
        }
    }
}

/// Lo que ocupa cada uno en la pantalla.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Panel(pub Switch);

pub struct InstrumentsPlugin {
    pub remember: bool,
}

impl Plugin for InstrumentsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Instruments::new(self.remember.then(|| prefs::file("instrumentos.txt")).flatten()))
            .init_resource::<Reach>()
            .add_systems(Update, (flip, show).chain())
            .add_systems(PreUpdate, choose_reach.run_if(resource_exists::<Terrain>))
            .add_plugins((minimap::MinimapPlugin, radar::RadarPlugin, scope::ScopePlugin));
    }
}

fn flip(mut asked: MessageReader<Switch>, mut instruments: ResMut<Instruments>) {
    for &switch in asked.read() {
        instruments.flip(switch);
    }
}

fn choose_reach(terrain: Res<Terrain>, player: Query<&Transform, With<Player>>, mut reach: ResMut<Reach>) {
    let Ok(place) = player.single() else { return };
    let margin = if reach.0 == TOWN_RANGE { LEAVING } else { 0.0 };
    let among_houses = terrain.town().is_some_and(|town| town.inside(place.translation.xz(), margin));
    reach.set_if_neq(Reach(if among_houses { TOWN_RANGE } else { RANGE }));
}

/// Por la mira y por los binoculares solo se ven los aparatos de puntería, y en la pausa se van para no pisarse con el menú.
fn show(
    instruments: Res<Instruments>,
    eyepiece: Eyepiece,
    menu: Option<Res<Menu>>,
    mut panels: Query<(&Panel, &mut Visibility)>,
) {
    let away = eyepiece.up() || menu.is_some_and(|menu| menu.open());
    for (panel, mut visibility) in &mut panels {
        let on = match panel.0 {
            Switch::Map => instruments.map,
            Switch::Radar => instruments.radar,
        };
        visibility.set_if_neq(if on && !away { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// Rumbo de brújula de una dirección, en radianes: 0 es el norte y crece hacia el este.
fn bearing(way: Vec3) -> f32 {
    way.x.atan2(-way.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_radar_starts_on_and_the_choice_is_remembered() {
        let file = std::env::temp_dir().join(format!("tanquetta-instrumentos-{}/instrumentos.txt", std::process::id()));
        let state = || {
            let saved = Instruments::new(Some(file.clone()));
            (saved.map, saved.radar)
        };
        assert_eq!(state(), (false, true));
        let mut instruments = Instruments::new(Some(file.clone()));
        instruments.flip(Switch::Map);
        assert_eq!(state(), (true, true));
        instruments.flip(Switch::Radar);
        assert_eq!(state(), (true, false));
        instruments.flip(Switch::Map);
        assert_eq!(state(), (false, false));
        // Lo que se guardaba cuando el minimapa venía prendido.
        prefs::write(Some(&file), "mapa radar").unwrap();
        assert_eq!(state(), (false, true));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn bearings_are_those_of_a_compass() {
        for (way, degrees) in [(Vec3::NEG_Z, 0.0), (Vec3::X, 90.0), (Vec3::NEG_X, -90.0)] {
            assert!((bearing(way).to_degrees() - degrees).abs() < 1e-3);
        }
    }
}
