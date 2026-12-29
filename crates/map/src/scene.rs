use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use common::{Message, Pair};
use glam::Vec2;
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize};

use crate::{Ground, Land, Model, SIZE, Skill, Sky, Stowage, town::Footprint};

/// Hasta dónde se pueden poner tanques, desde el centro: un poco antes de los bordes invisibles.
pub const EDGE: f32 = SIZE / 2.0 - 25.0;
/// Versión del formato de los archivos.
const VERSION: u32 = 1;
/// El mapa que se juega si no se pide otro, en la carpeta `maps` (pedido de Emi).
const USUAL: &str = "sidi-bou-zid.ron";
/// El original, que va dentro del programa: reemplaza al de siempre si falta el archivo, y es el de las pruebas.
const DEMO: &str = include_str!("../../../assets/data/maps/demo.ron");
const HEADER: &str = "// Mapa de Tanquetta. Se edita con: cargo run -p editor --release\n\
    // Posiciones en metros desde el centro: (este, sur). Rumbos en grados desde el norte, hacia el este.\n";
/// Nombre de un mapa al que todavía no se le puso ninguno.
pub const UNTITLED: Pair = ("Untitled", "Sin título");

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub version: u32,
    pub name: String,
    pub land: Land,
    /// Los mapas anteriores no lo tienen: siguen siendo de tarde y despejados.
    #[serde(default)]
    pub sky: Sky,
    pub player: Unit,
    pub enemies: Vec<Unit>,
}

/// Un tanque del mapa.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub model: Model,
    pub at: (f32, f32),
    /// Rumbo del casco, y de la torreta respecto del casco, en grados.
    pub heading: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turret: f32,
    #[serde(default, skip_serializing_if = "Motion::is_fixed")]
    pub motion: Motion,
    /// Qué tan buena es su tripulación. En el del jugador no cuenta.
    #[serde(default, skip_serializing_if = "Skill::is_usual")]
    pub skill: Skill,
    /// Daño con el que empieza, de 0 a 100. Con 100 es una carcasa quemada.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub damage: f32,
    /// Hay que dejarlo fuera de combate para ganar.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub objective: bool,
    /// Tiros de cada munición. Las que no figuran llevan la dotación normal.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ammo: BTreeMap<String, u32>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum Motion {
    #[default]
    Fixed,
    /// Recorre al azar una zona de este radio, en metros, alrededor de donde empieza.
    Patrol(f32),
}

impl Motion {
    fn is_fixed(&self) -> bool {
        *self == Self::Fixed
    }
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}
fn is_true(value: &bool) -> bool {
    *value
}
fn yes() -> bool {
    true
}

/// A qué tanque del mapa se refiere algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    Player,
    Enemy(usize),
}

/// Algo del mapa que conviene revisar antes de jugarlo.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub who: Option<Who>,
    pub text: Message,
}

impl Unit {
    pub fn new(model: Model, at: Vec2, heading: f32) -> Self {
        Self {
            model,
            at: at.into(),
            heading,
            turret: 0.0,
            motion: Motion::Fixed,
            skill: Skill::default(),
            damage: 0.0,
            objective: true,
            ammo: BTreeMap::new(),
        }
    }

    /// Cambia de tanque. La munición vuelve a la normal: la del otro no le sirve.
    pub fn change_model(&mut self, model: Model) {
        if model != self.model {
            self.model = model;
            self.ammo.clear();
        }
    }

    pub fn position(&self) -> Vec2 {
        self.at.into()
    }

    /// Ya es una carcasa quemada.
    pub fn wrecked(&self) -> bool {
        self.damage >= 100.0
    }

    /// Hay que destruirlo para ganar.
    pub fn counts(&self) -> bool {
        self.objective && !self.wrecked()
    }

    /// Tiros que lleva de una munición.
    pub fn rounds(&self, name: &str) -> u32 {
        let normal = || {
            let loads = self.model.sheet().stowage.iter().flat_map(|stowage| &stowage.loads);
            loads.into_iter().find(|load| load.name == name).map_or(0, |load| load.count)
        };
        self.ammo.get(name).copied().unwrap_or_else(normal)
    }

    /// Cambia los tiros de una munición, sin pasarse de los que entran en el tanque.
    pub fn set_rounds(&mut self, stowage: &Stowage, name: &str, count: u32) {
        let others: u32 = stowage.loads.iter().filter(|load| load.name != name).map(|load| self.rounds(&load.name)).sum();
        let count = count.min(stowage.capacity.saturating_sub(others)) / stowage.step * stowage.step;
        match stowage.loads.iter().find(|load| load.name == name) {
            Some(load) if load.count == count => _ = self.ammo.remove(name),
            Some(_) => _ = self.ammo.insert(name.into(), count),
            None => {}
        }
    }

    /// Tiros del arma principal.
    pub fn shells(&self) -> u32 {
        self.model.sheet().stowage[0].loads.iter().map(|load| self.rounds(&load.name)).sum()
    }

    /// Deja todo dentro de lo posible, aunque el archivo se haya escrito a mano.
    fn tidy(&mut self) {
        let limit = |value: f32, from: f32, to: f32| if value.is_finite() { value.clamp(from, to) } else { from };
        self.at = (limit(self.at.0, -EDGE, EDGE), limit(self.at.1, -EDGE, EDGE));
        self.heading = limit(self.heading, -3600.0, 3600.0).rem_euclid(360.0);
        self.turret = limit(self.turret, -180.0, 180.0);
        self.damage = limit(self.damage, 0.0, 100.0);
        if let Motion::Patrol(radius) = &mut self.motion {
            *radius = limit(*radius, 25.0, 400.0);
        }
        let given = std::mem::take(&mut self.ammo);
        for stowage in &self.model.sheet().stowage {
            // Primero se vacía el arma: si no, lo que falta poner cuenta como dotación normal y no deja lugar.
            let wanted: Vec<_> = stowage.loads.iter().map(|load| given.get(&load.name).copied().unwrap_or(load.count)).collect();
            for load in &stowage.loads {
                self.ammo.insert(load.name.clone(), 0);
            }
            for (load, count) in stowage.loads.iter().zip(wanted) {
                self.set_rounds(stowage, &load.name, count);
            }
        }
    }
}

impl Map {
    /// El mapa de la demo.
    pub fn demo() -> Self {
        Self::parse(DEMO).unwrap_or_else(|error| panic!("demo.ron: {}", error.0))
    }

    /// El que se juega si no se pide otro. Se lee del archivo cada vez, así vale lo último que se guardó con el editor.
    pub fn usual() -> Result<Self, Message> {
        usual_file().map_or_else(|| Ok(Self::demo()), |path| Self::load(&path))
    }

    /// Un mapa nuevo: solo el jugador, en el centro.
    pub fn new(seed: u32) -> Self {
        let mut land = Land::default();
        land.reseed(seed);
        Self {
            version: VERSION,
            name: UNTITLED.0.into(),
            land,
            sky: Sky::default(),
            player: Unit::new(Model::PanzerII, Vec2::ZERO, 0.0),
            enemies: Vec::new(),
        }
    }

    /// Pone el cielo que le toca al paisaje. Hay que llamarlo al cambiar uno de los dos.
    pub fn settle(&mut self) {
        self.sky.climate = self.land.climate;
    }

    pub fn unit(&self, who: Who) -> Option<&Unit> {
        match who {
            Who::Player => Some(&self.player),
            Who::Enemy(index) => self.enemies.get(index),
        }
    }

    pub fn unit_mut(&mut self, who: Who) -> Option<&mut Unit> {
        match who {
            Who::Player => Some(&mut self.player),
            Who::Enemy(index) => self.enemies.get_mut(index),
        }
    }

    /// Todos los tanques, el del jugador primero.
    pub fn units(&self) -> impl Iterator<Item = (Who, &Unit)> {
        let enemies = self.enemies.iter().enumerate().map(|(i, unit)| (Who::Enemy(i), unit));
        std::iter::once((Who::Player, &self.player)).chain(enemies)
    }

    /// Lugares sin rocas ni plantas, para que los tanques no aparezcan encima de una: centro y radio.
    pub fn clearings(&self) -> Vec<(Vec2, f32)> {
        self.units().map(|(_, unit)| (unit.position(), 5.5)).collect()
    }

    pub fn parse(text: &str) -> Result<Self, Message> {
        let mut map: Self = ron::from_str(text)
            .map_err(|error| (format!("the file makes no sense ({error})"), format!("no se entiende el archivo ({error})")))?;
        if map.version > VERSION {
            return Err(both(("it was saved by a newer version of the editor", "lo guardó una versión más nueva del editor")));
        }
        std::iter::once(&mut map.player).chain(&mut map.enemies).for_each(Unit::tidy);
        // El jugador siempre empieza en condiciones de jugar.
        map.player.damage = map.player.damage.min(90.0);
        (map.player.motion, map.player.skill) = (Motion::Fixed, Skill::default());
        map.sky.tidy();
        map.settle();
        let land = &mut map.land;
        if let Some(town) = &mut land.town {
            town.tidy();
        }
        for value in [&mut land.waves, &mut land.wadis, &mut land.mountains, &mut land.rocks, &mut land.plants] {
            *value = if value.is_finite() { value.clamp(0.0, 3.0) } else { 1.0 };
        }
        Ok(map)
    }

    pub fn load(path: &Path) -> Result<Self, Message> {
        let place = path.display();
        let text = fs::read_to_string(path)
            .map_err(|error| (format!("could not open {place}: {error}"), format!("no se pudo abrir {place}: {error}")))?;
        Self::parse(&text).map_err(|(english, spanish)| (format!("{place}: {english}"), format!("{place}: {spanish}")))
    }

    /// Lo guarda entero o no toca nada: primero escribe al lado y después reemplaza.
    pub fn save(&self, path: &Path) -> Result<(), Message> {
        let style = PrettyConfig::new().depth_limit(4).struct_names(false);
        let text = ron::ser::to_string_pretty(self, style).map_err(|error| (error.to_string(), error.to_string()))?;
        let draft = path.with_extension("ron.tmp");
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&draft, format!("{HEADER}{text}\n")))
            .and_then(|()| fs::rename(&draft, path))
            .map_err(|error| {
                let place = path.display();
                (format!("could not save {place}: {error}"), format!("no se pudo guardar {place}: {error}"))
            })
    }

    /// Busca un mapa por su nombre, el de su archivo o una ruta.
    pub fn find(wanted: &str) -> Result<Self, Message> {
        if wanted.eq_ignore_ascii_case("demo") {
            return Ok(Self::demo());
        }
        let path = Path::new(wanted);
        if path.is_file() {
            return Self::load(path);
        }
        let (folder, maps) = (folder(), saved());
        let stem = wanted.strip_suffix(".ron").unwrap_or(wanted).to_lowercase();
        let file = maps.iter().find(|path| path.file_stem().is_some_and(|name| name.to_string_lossy().to_lowercase() == stem));
        if let Some(path) = file {
            return Self::load(path);
        }
        if let Some(map) = maps.iter().filter_map(|path| Self::load(path).ok()).find(|map| map.name.to_lowercase() == stem) {
            return Ok(map);
        }
        let names: Vec<_> = maps.iter().filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned())).collect();
        let list = |none: &str| if names.is_empty() { none.into() } else { names.join(", ") };
        let (folder, english, spanish) = (folder.display(), list("none"), list("ninguno"));
        Err((
            format!("there is no map called “{wanted}” in {folder}. There is: demo (the original one); saved: {english}"),
            format!("no hay ningún mapa «{wanted}» en {folder}. Hay: demo (el original); guardados: {spanish}"),
        ))
    }

    /// Lo que conviene revisar antes de jugarlo.
    pub fn problems(&self, ground: &Ground) -> Vec<Problem> {
        let mut problems = Vec::new();
        for (who, unit) in self.units() {
            let mut warn = |text: Message| problems.push(Problem { who: Some(who), text });
            let slope = ground.slope(unit.at.0, unit.at.1, 2.5);
            if slope > 25.0 && !unit.wrecked() {
                warn((
                    format!("it is on a {slope:.0}° slope: it may slide or roll over"),
                    format!("está en una pendiente de {slope:.0}°: puede patinar o volcar"),
                ));
            }
            if let Some(town) = ground.town().filter(|town| town.covers(unit.position())) {
                let (long, wide) = unit.model.sheet().size;
                let body = Footprint {
                    at: unit.position(),
                    half: Vec2::new(wide, long) / 2.0,
                    along: Vec2::from_angle(unit.heading.to_radians()),
                };
                if town.solids().any(|(solid, _)| solid.overlap(&body) > 0.0) || town.room(unit.position()) < wide / 2.0 {
                    warn(both(("it is inside a house or a wall", "está metido en una casa o en una tapia")));
                }
            }
            if let (Motion::Patrol(radius), false) = (unit.motion, unit.wrecked()) {
                let points = (0..60).map(|i| {
                    let reach = radius * ((i as f32 + 0.5) / 60.0).sqrt();
                    unit.position() + Vec2::from_angle(i as f32 * 2.4) * reach
                });
                // El conductor no toma tramos de más de 14°.
                let gentle = points.filter(|at| at.abs().max_element() < EDGE && ground.slope(at.x, at.y, 2.5) < 14.0);
                if gentle.count() < 24 {
                    warn(both((
                        "almost all of its area is too steep to patrol",
                        "casi toda su zona es demasiado empinada para patrullar",
                    )));
                }
            }
            let near = |(other, place): (Who, &Unit)| other != who && place.position().distance(unit.position()) < 6.5;
            if self.units().any(near) {
                warn(both(("it is on top of another tank", "está encima de otro tanque")));
            }
            if who == Who::Player && unit.shells() == 0 {
                warn(both(("it has no ammunition for the cannon", "no lleva munición para el cañón")));
            }
        }
        if !self.enemies.iter().any(Unit::counts) {
            let text = both((
                "there is no enemy to destroy: you can drive around, but not win",
                "no hay ningún enemigo que destruir: se puede recorrer, pero no ganar",
            ));
            problems.push(Problem { who: None, text });
        }
        problems
    }
}

fn both((english, spanish): Pair) -> Message {
    (english.into(), spanish.into())
}

/// Carpeta de los mapas guardados: `maps`, al lado de `assets`.
pub fn folder() -> PathBuf {
    let holds_assets = |path: &PathBuf| path.join("assets/data").is_dir();
    let given = std::env::var_os("BEVY_ASSET_ROOT").map(PathBuf::from);
    let here = std::env::current_dir().ok();
    let beside = std::env::current_exe().ok().into_iter().flat_map(|exe| exe.ancestors().map(PathBuf::from).collect::<Vec<_>>());
    let root = given.into_iter().chain(here.clone()).chain(beside).find(holds_assets);
    root.or(here).unwrap_or_default().join("maps")
}

/// Archivo del mapa que se juega si no se pide otro, si está.
pub fn usual_file() -> Option<PathBuf> {
    Some(folder().join(USUAL)).filter(|path| path.is_file())
}

/// Los mapas guardados, por orden alfabético.
pub fn saved() -> Vec<PathBuf> {
    let files = fs::read_dir(folder()).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut maps: Vec<_> = files.filter(|path| path.extension().is_some_and(|extension| extension == "ron")).collect();
    maps.sort();
    maps
}
