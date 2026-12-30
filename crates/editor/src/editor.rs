//! Estado del editor: el mapa abierto, lo elegido, la historia para deshacer, y lo que hacen los menús y las teclas.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::Arc,
};

use common::{Lang, Message, Pair, prefs};
use eframe::egui::{Context, Key, KeyboardShortcut, Modifiers, Pos2, TextureHandle, Ui, Vec2, ViewportCommand};
use map::{EDGE, Ground, Land, Map, Model, Motion, Skill, Town, Unit, Who};

use crate::{
    canvas::{Gesture, Painted},
    relief::{Field, Style, Workshop},
    start::{Pictures, Setting},
    trackpad::Trackpad,
    view::{View, bearing},
};

/// Título de la ventana.
pub const TITLE: Pair = ("Tanquetta map editor", "Editor de mapas de Tanquetta");
/// Cómo se llaman los archivos en las ventanas de abrir y guardar.
const FILTER: Pair = ("Tanquetta maps", "Mapas de Tanquetta");
/// Pasos que se pueden deshacer.
const HISTORY: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Elegir, mover y girar tanques, y correr el mapa.
    Select,
    Player,
    Enemy,
    Ruler,
    Circle,
}

/// Una medición. Queda a la vista hasta que se borra, y no se guarda con el mapa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    pub from: Vec2,
    pub to: Vec2,
    pub round: bool,
}

/// La ficha que se abre con el clic derecho.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Card {
    Unit(Who),
    Measure(usize),
    Spot(Vec2),
}

/// Lo que se pidió hacer y puede perder cambios sin guardar.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    New(Setting),
    Open,
    OpenFile(PathBuf),
    OpenDemo,
    Quit,
}

pub struct Notice {
    pub text: String,
    pub error: bool,
    pub until: f64,
}

pub struct Editor {
    pub lang: Lang,
    /// Dónde se recuerda el idioma. Las pruebas y las capturas no lo guardan.
    pub lang_file: Option<PathBuf>,
    pub map: Map,
    /// Archivo del mapa, si ya se guardó.
    pub path: Option<PathBuf>,
    /// Como está en el disco.
    saved: Map,
    /// Como quedó después del último cambio terminado, y los estados anteriores y siguientes.
    stable: Map,
    past: Vec<Map>,
    future: Vec<Map>,

    pub field: Arc<Field>,
    pub workshop: Workshop,
    pub texture: Option<TextureHandle>,
    pub painted: Option<Painted>,

    pub view: View,
    pub style: Style,
    pub show_grid: bool,
    pub show_plants: bool,
    /// Con dos dedos sobre el pad se acerca y aleja, en vez de correr el mapa.
    pub fingers_zoom: bool,
    pub tool: Tool,
    /// Qué tanque se agrega como enemigo.
    pub enemy: Model,
    /// Tripulación de los enemigos nuevos.
    pub skill: Skill,
    pub selected: Option<Who>,
    pub card: Option<(Card, Pos2, u64)>,
    cards: u64,
    pub measures: Vec<Measure>,
    pub gesture: Gesture,
    pub trackpad: Trackpad,
    /// Punto que queda quieto mientras se acerca o se aleja con tres dedos.
    pub swipe: Option<Pos2>,
    /// La flecha está quieta, por ese gesto.
    pub frozen: bool,
    pub hover: Option<Vec2>,

    pub notice: Option<Notice>,
    /// Pedido que espera la respuesta sobre los cambios sin guardar.
    pub asking: Option<Request>,
    pub help: bool,
    /// La ventanita para elegir de dónde es un mapa nuevo, y sus fotos.
    pub starting: bool,
    pub pictures: Pictures,
    /// Cierra sin preguntar.
    pub leaving: bool,
    title: String,
    game: Option<Child>,
}

impl Editor {
    pub fn new(ctx: &Context, map: Map, path: Option<PathBuf>) -> Self {
        let field = Arc::new(Field::new(map.land.clone()));
        Self {
            lang: Lang::default(),
            lang_file: None,
            path,
            saved: map.clone(),
            stable: map.clone(),
            map,
            past: Vec::new(),
            future: Vec::new(),
            field,
            workshop: Workshop::new(ctx.clone()),
            texture: None,
            painted: None,
            view: View::new(),
            style: Style::Relief,
            show_grid: true,
            show_plants: true,
            fingers_zoom: false,
            tool: Tool::Select,
            enemy: Model::Sherman,
            skill: Skill::default(),
            selected: None,
            card: None,
            cards: 0,
            measures: Vec::new(),
            gesture: Gesture::None,
            trackpad: Trackpad::default(),
            swipe: None,
            frozen: false,
            hover: None,
            notice: None,
            asking: None,
            help: false,
            starting: false,
            pictures: Pictures::default(),
            leaving: false,
            title: String::new(),
            game: None,
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        if ctx.input(|input| input.viewport().close_requested()) && !self.leaving && self.changed() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.asking = Some(Request::Quit);
        }
        self.watch_game(&ctx);

        crate::panels::menu_bar(self, ui);
        crate::panels::status_bar(self, ui);
        crate::panels::tool_bar(self, ui);
        crate::panels::side_panel(self, ui);
        crate::canvas::show(self, ui);
        crate::panels::card(self, &ctx);
        crate::panels::dialogs(self, &ctx);

        self.workshop.request(&self.map.land, &self.field.land);
        if let Some(field) = self.workshop.collect() {
            self.field = field;
        }
        // Un cambio está terminado cuando se suelta el botón o se sale del campo de texto: así, arrastrar cuenta como un solo paso.
        let busy = ctx.input(|input| input.pointer.any_down()) || ctx.egui_wants_keyboard_input();
        if !busy && self.gesture == Gesture::None {
            self.settle();
        }
        self.update_title(&ctx);
    }

    /// Cambia el idioma, también para el juego.
    pub fn speak(&mut self, ctx: &Context, lang: Lang) {
        self.lang = lang;
        if let Err(error) = prefs::write(self.lang_file.as_deref(), lang.code()) {
            self.say(ctx, error, true);
        }
    }

    /// Si hay cambios sin guardar.
    pub fn changed(&self) -> bool {
        self.map != self.saved
    }

    /// Da por terminado el cambio en curso.
    fn settle(&mut self) {
        if self.map != self.stable {
            self.past.push(std::mem::replace(&mut self.stable, self.map.clone()));
            if self.past.len() > HISTORY {
                self.past.remove(0);
            }
            self.future.clear();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty() || self.map != self.stable
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) {
        self.settle();
        if let Some(map) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.stable, map));
            self.restore();
        }
    }

    pub fn redo(&mut self) {
        self.settle();
        if let Some(map) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.stable, map));
            self.restore();
        }
    }

    fn restore(&mut self) {
        self.map = self.stable.clone();
        self.gesture = Gesture::None;
        if self.selected.is_some_and(|who| self.map.unit(who).is_none()) {
            self.selected = None;
        }
        if self.card.is_some_and(|(card, ..)| matches!(card, Card::Unit(who) if self.map.unit(who).is_none())) {
            self.card = None;
        }
    }

    pub fn say(&mut self, ctx: &Context, text: impl Into<String>, error: bool) {
        let until = ctx.input(|input| input.time) + if error { 12.0 } else { 5.0 };
        self.notice = Some(Notice { text: text.into(), error, until });
    }

    /// Avisa un error de los mapas.
    fn complain(&mut self, ctx: &Context, error: &Message) {
        self.say(ctx, self.lang.read(error), true);
    }

    /// Abre la ficha al lado del punto, del lado en el que entre.
    pub fn open_card(&mut self, card: Card, beside: Pos2) {
        let whole = card_width(card) + 16.0;
        let right = beside.x + 22.0 + whole < self.view.rect.right();
        let at = beside + Vec2::new(if right { 22.0 } else { -22.0 - whole }, 8.0);
        self.cards += 1;
        self.card = Some((card, at, self.cards));
        if let Card::Unit(who) = card {
            self.selected = Some(who);
        }
    }

    /// Terreno nuevo al azar. Las cantidades elegidas quedan como estaban, y los tanques también.
    pub fn generate(&mut self) {
        let now = std::time::UNIX_EPOCH.elapsed().map_or(1, |time| time.as_nanos() as u64);
        // Números cortos, fáciles de anotar para volver a sacar el mismo terreno.
        self.map.land.reseed((now.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as u32 % 1_000_000);
    }

    /// Ubica el tanque del jugador.
    pub fn bring(&mut self, at: Vec2) -> Who {
        self.map.player.at = map_point(at);
        Who::Player
    }

    /// Agrega un enemigo que mira al jugador.
    pub fn add(&mut self, model: Model, at: Vec2) -> Who {
        let at = map_point(at);
        let toward = bearing(at.into(), self.map.player.at.into());
        self.map.enemies.push(Unit { skill: self.skill, ..Unit::new(model, at.into(), toward.round()) });
        Who::Enemy(self.map.enemies.len() - 1)
    }

    pub fn remove(&mut self, who: Who) {
        let Who::Enemy(index) = who else { return };
        if index < self.map.enemies.len() {
            self.map.enemies.remove(index);
            self.selected = None;
            self.card = None;
        }
    }

    pub fn duplicate(&mut self, who: Who) {
        // Hay un solo jugador.
        if let (Who::Enemy(_), Some(mut unit)) = (who, self.map.unit(who).cloned()) {
            unit.at = map_point(Vec2::from(unit.at) + Vec2::new(14.0, 14.0));
            self.map.enemies.push(unit);
            self.selected = Some(Who::Enemy(self.map.enemies.len() - 1));
            self.card = None;
        }
    }

    pub fn name_of(&self, who: Who) -> String {
        match (who, self.map.unit(who)) {
            (Who::Player, _) => format!("{} ({})", self.map.player.model.sheet().short, self.lang.of(("you", "vos"))),
            (Who::Enemy(index), Some(unit)) => format!("{} {}", unit.model.sheet().short, index + 1),
            _ => String::new(),
        }
    }

    /// Hace lo pedido, salvo que se pierdan cambios: en ese caso pregunta antes.
    pub fn request(&mut self, ctx: &Context, request: Request) {
        if self.changed() {
            self.asking = Some(request);
        } else {
            self.fulfil(ctx, request);
        }
    }

    pub fn fulfil(&mut self, ctx: &Context, request: Request) {
        self.asking = None;
        match request {
            Request::New(setting) => {
                self.starting = false;
                let mut map = Map::new(0);
                map.name = self.lang.of(map::UNTITLED).into();
                map.land = Land { rocks: self.map.land.rocks, plants: self.map.land.plants, ..map.land };
                self.replace(map, None);
                self.generate();
                setting.apply(&mut self.map);
                // Un mapa recién creado no tiene nada que perder.
                (self.saved, self.stable) = (self.map.clone(), self.map.clone());
            }
            Request::Open => {
                let dialog = rfd::FileDialog::new()
                    .set_title(self.lang.of(("Open a map", "Abrir un mapa")))
                    .add_filter(self.lang.of(FILTER), &["ron"]);
                if let Some(path) = dialog.set_directory(map::folder()).pick_file() {
                    self.open_file(ctx, &path);
                }
            }
            Request::OpenFile(path) => self.open_file(ctx, &path),
            Request::OpenDemo => self.replace(Map::demo(), None),
            Request::Quit => {
                self.leaving = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn open_file(&mut self, ctx: &Context, path: &Path) {
        match Map::load(path) {
            Ok(map) => {
                self.say(ctx, format!("{}: {}", self.lang.of(("Opened", "Abierto")), map.name), false);
                self.replace(map, Some(path.into()));
            }
            Err(error) => self.complain(ctx, &error),
        }
    }

    fn replace(&mut self, map: Map, path: Option<PathBuf>) {
        (self.saved, self.stable, self.map, self.path) = (map.clone(), map.clone(), map, path);
        self.past.clear();
        self.future.clear();
        (self.selected, self.card, self.gesture, self.tool) = (None, None, Gesture::None, Tool::Select);
        self.measures.clear();
        self.view.fit();
    }

    /// Guarda en su archivo, o pregunta dónde. Devuelve si quedó guardado.
    pub fn save(&mut self, ctx: &Context, elsewhere: bool) -> bool {
        let path = match &self.path {
            Some(path) if !elsewhere => path.clone(),
            _ => {
                let folder = map::folder();
                _ = std::fs::create_dir_all(&folder);
                let dialog = rfd::FileDialog::new()
                    .set_title(self.lang.of(("Save the map", "Guardar el mapa")))
                    .add_filter(self.lang.of(FILTER), &["ron"]);
                let file = format!("{}.ron", file_name(&self.map.name));
                let Some(path) = dialog.set_directory(folder).set_file_name(file).save_file() else { return false };
                path
            }
        };
        self.save_to(ctx, &path)
    }

    pub fn save_to(&mut self, ctx: &Context, path: &Path) -> bool {
        let path = if path.extension().is_some() { path.to_path_buf() } else { path.with_extension("ron") };
        if self.map.name.trim().is_empty() || [map::UNTITLED.0, map::UNTITLED.1].contains(&self.map.name.as_str()) {
            self.map.name =
                path.file_stem().map_or(self.lang.of(map::UNTITLED).into(), |stem| stem.to_string_lossy().into_owned());
        }
        match self.map.save(&path) {
            Ok(()) => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let text = self.lang.of((
                    format!("Saved. To play it: the “Play” button, or --map {name}"),
                    format!("Guardado. Para jugarlo: botón «Jugar», o --map {name}"),
                ));
                self.say(ctx, text, false);
                self.saved = self.map.clone();
                if !map::minimap::fresh(&path, &self.map.land)
                    && let Err(error) = self.draw_minimap(&path)
                {
                    self.complain(ctx, &error);
                }
                self.path = Some(path);
                true
            }
            Err(error) => {
                self.complain(ctx, &error);
                false
            }
        }
    }

    /// Vuelve a dibujar el minimapa que se guarda al lado del mapa.
    pub fn rebuild_minimap(&mut self, ctx: &Context) {
        let Some(path) = self.path.clone() else {
            let text = self
                .lang
                .of(("Save the map first: the minimap is kept next to it", "Primero guardá el mapa: el minimapa va al lado"));
            return self.say(ctx, text, true);
        };
        match self.draw_minimap(&path) {
            Ok(()) => {
                let text = self.lang.of(("Minimap rebuilt", "Minimapa reconstruido"));
                self.say(ctx, text, false);
            }
            Err(error) => self.complain(ctx, &error),
        }
    }

    fn draw_minimap(&self, path: &Path) -> Result<(), Message> {
        // Si se acaba de cambiar el terreno, el que está a la vista todavía es el anterior.
        if self.field.land == self.map.land {
            map::minimap::save(path, &self.field.ground)
        } else {
            map::minimap::save(path, &Ground::new(&self.map.land))
        }
    }

    /// Pone un pueblo en el medio del mapa, o lo saca.
    pub fn toggle_town(&mut self) {
        self.map.land.town = match self.map.land.town {
            Some(_) => None,
            None => Some(Town { seed: self.map.land.seed % 1000, ..Town::default() }),
        };
    }

    /// Abre el juego con el mapa tal como está, aunque no se haya guardado.
    pub fn play(&mut self, ctx: &Context) {
        if self.playing() {
            return self.say(ctx, self.lang.of(("The game is already open", "El juego ya está abierto")), false);
        }
        let draft = std::env::temp_dir().join("tanquetta-prueba.ron");
        if let Err(error) = self.map.save(&draft) {
            return self.complain(ctx, &error);
        }
        let root = map::folder().parent().map(Path::to_path_buf).unwrap_or_default();
        // Con el código a mano lo abre Cargo, que lo compila solo si hace falta; si no, el ejecutable que está al lado del editor.
        let mut command = if root.join("Cargo.toml").is_file() {
            let mut cargo = Command::new("cargo");
            cargo.args(["run", "-p", "game", "--release", "--"]);
            cargo
        } else {
            let beside = std::env::current_exe().unwrap_or_default().with_file_name("tanquetta");
            Command::new(beside.with_extension(std::env::consts::EXE_EXTENSION))
        };
        // Desde el editor se va directo al mapa, sin pasar por la presentación.
        command.arg("--map").arg(&draft).arg("--skip-menu").current_dir(&root).env("BEVY_ASSET_ROOT", &root);
        match command.spawn() {
            Ok(child) => {
                self.game = Some(child);
                let text = self.lang.of((
                    "Opening the game… The first time it may take a couple of minutes to compile",
                    "Abriendo el juego… La primera vez puede tardar un par de minutos en compilar",
                ));
                self.say(ctx, text, false);
            }
            Err(error) => {
                let text = self.lang.of(("The game could not be opened", "No se pudo abrir el juego"));
                self.say(ctx, format!("{text}: {error}"), true);
            }
        }
    }

    pub fn playing(&self) -> bool {
        self.game.is_some()
    }

    fn watch_game(&mut self, ctx: &Context) {
        let Some(child) = &mut self.game else { return };
        match child.try_wait() {
            Ok(None) => ctx.request_repaint_after(std::time::Duration::from_millis(500)),
            Ok(Some(status)) => {
                self.game = None;
                if !status.success() {
                    let text = self.lang.of((
                        "The game closed with an error: the details are in the terminal",
                        "El juego se cerró con un error: el detalle está en la terminal",
                    ));
                    self.say(ctx, text, true);
                }
            }
            Err(_) => self.game = None,
        }
    }

    fn update_title(&mut self, ctx: &Context) {
        let mark = if self.changed() { self.lang.of((" (not saved)", " (sin guardar)")) } else { "" };
        let title = format!("{}{mark} · {}", self.map.name, self.lang.of(TITLE));
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.asking.is_some() || self.starting {
            return;
        }
        let pressed =
            |modifiers: Modifiers, key: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)));
        let command = Modifiers::COMMAND;
        // Las combinaciones más largas van primero: si no, las cortas se las llevan.
        if pressed(command | Modifiers::SHIFT, Key::S) {
            self.save(ctx, true);
        }
        if pressed(command, Key::S) {
            self.save(ctx, false);
        }
        if pressed(command, Key::O) {
            self.request(ctx, Request::Open);
        }
        if pressed(command, Key::Q) {
            self.request(ctx, Request::Quit);
        }
        if pressed(command, Key::N) {
            self.starting = true;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if pressed(command | Modifiers::SHIFT, Key::Z) || pressed(command, Key::Y) {
            self.redo();
        }
        if pressed(command, Key::Z) {
            self.undo();
        }
        if let (true, Some(who)) = (pressed(command, Key::D), self.selected) {
            self.duplicate(who);
        }
        let none = Modifiers::NONE;
        for (key, tool) in
            [(Key::V, Tool::Select), (Key::P, Tool::Player), (Key::E, Tool::Enemy), (Key::R, Tool::Ruler), (Key::C, Tool::Circle)]
        {
            if pressed(none, key) {
                self.tool = tool;
            }
        }
        if pressed(none, Key::G) {
            self.generate();
        }
        if pressed(none, Key::F) {
            self.view.fit();
        }
        if (pressed(none, Key::Delete) || pressed(none, Key::Backspace))
            && let Some(who) = self.selected
        {
            self.remove(who);
        }
        if pressed(none, Key::Escape) {
            self.escape();
        }
    }

    /// Cierra lo que esté abierto, de lo más nuevo a lo más viejo.
    fn escape(&mut self) {
        if let Gesture::Stretch { index, .. } = self.gesture {
            self.measures.remove(index);
            self.gesture = Gesture::None;
        } else if self.help {
            self.help = false;
        } else if self.card.is_some() {
            self.card = None;
        } else if self.tool != Tool::Select {
            self.tool = Tool::Select;
        } else {
            self.selected = None;
        }
    }
}

/// Ancho fijo de cada ficha: así aparece de una en su lugar.
pub fn card_width(card: Card) -> f32 {
    match card {
        Card::Unit(_) => 336.0,
        Card::Measure(_) => 290.0,
        Card::Spot(_) => 250.0,
    }
}

/// Un punto del mapa redondeado al decímetro y sin pasarse de los bordes.
pub fn map_point(at: Vec2) -> (f32, f32) {
    let tidy = |v: f32| (v.clamp(-EDGE, EDGE) * 10.0).round() / 10.0;
    (tidy(at.x), tidy(at.y))
}

/// Nombre de archivo a partir del nombre del mapa, cómodo para escribir en la terminal: «Paso de Kasserine» → «paso-de-kasserine».
pub fn file_name(name: &str) -> String {
    let lower = name.to_lowercase();
    let plain = lower.chars().map(|c| match c {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        'ñ' => 'n',
        c if c.is_ascii_alphanumeric() => c,
        _ => '-',
    });
    let words: String = plain.collect();
    let slug = words.split('-').filter(|word| !word.is_empty()).collect::<Vec<_>>().join("-");
    if slug.is_empty() { "map".into() } else { slug }
}

/// Zona que recorre un tanque, si se mueve.
pub fn patrol_radius(unit: &Unit) -> Option<f32> {
    match unit.motion {
        Motion::Patrol(radius) if !unit.wrecked() => Some(radius),
        _ => None,
    }
}
