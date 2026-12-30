use std::{collections::BTreeMap, sync::OnceLock};

use common::Message;
use serde::{Deserialize, Serialize};

/// Tanques que se pueden poner en un mapa.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Model {
    PanzerII,
    Tiger,
    Sherman,
    Abrams,
}

/// Datos de un tanque para el editor, leídos de `assets/data/units.ron`.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub name: String,
    pub short: String,
    /// Largo y ancho, en metros.
    pub size: (f32, f32),
    pub height: f32,
    pub stowage: Vec<Stowage>,
}

/// Un arma y la munición que se guarda para ella.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Stowage {
    /// En inglés y en español, igual que `about`.
    pub weapon: Message,
    /// Tiros que entran en total, y de a cuántos vienen: el cargador.
    pub capacity: u32,
    pub step: u32,
    pub loads: Vec<Load>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Load {
    pub name: String,
    pub about: Message,
    /// Dotación normal.
    pub count: u32,
}

impl Sheet {
    /// Qué tan fácil es verlo de lejos, respecto de un Sherman.
    pub fn conspicuous(&self) -> f32 {
        let front = |sheet: &Self| sheet.size.1 * sheet.height;
        (front(self) / front(Model::Sherman.sheet())).sqrt()
    }
}

impl Model {
    pub const ALL: [Self; 4] = [Self::PanzerII, Self::Tiger, Self::Sherman, Self::Abrams];

    pub fn sheet(self) -> &'static Sheet {
        static SHEETS: OnceLock<BTreeMap<Model, Sheet>> = OnceLock::new();
        let sheets = SHEETS.get_or_init(|| {
            ron::from_str(include_str!("../../../assets/data/units.ron")).unwrap_or_else(|error| panic!("units.ron: {error}"))
        });
        &sheets[&self]
    }
}
