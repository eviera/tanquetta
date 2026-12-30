//! La presentación, la pausa y la ayuda.
//!
//! Mientras hay un menú abierto la partida está detenida: el tiempo del juego no corre y los controles no le llegan. La presentación
//! aparece enseguida y el mapa se carga atrás, tapado por ella. Se maneja con teclado, mouse o control.

mod help;
mod maps;
mod view;

use bevy::{
    input::{
        gamepad::GamepadButton,
        mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    },
    prelude::*,
    render::{ExtractSchedule, MainWorld, RenderApp, render_resource::PipelineCache},
    ui::UiGlobalTransform,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

use crate::{
    camera::Orbit,
    commander::Talk,
    controls::{CameraInput, RESTART_HOLD},
    lang::Lang,
    mission::Mission,
    tank::{Models, TankMaterials},
    world::{ChangeMap, Restart, Scenario, Travel},
};
use map::Map;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Main,
    Pause,
    /// La lista de mapas.
    Maps,
    Settings,
    /// Cuándo habla el comandante.
    Commander,
    Help,
    /// ¿Salir del juego?
    Quit,
    /// ¿Dejar esta partida?
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    NewGame,
    LoadMap,
    /// Uno de la lista.
    Map(usize),
    Settings,
    Language(Lang),
    Commander,
    Talk(Talk),
    Back,
    Help,
    Quit,
    Resume,
    Restart,
    MainMenu,
    Yes,
    No,
}

impl Choice {
    /// Nombre de su imagen, `textures/menu/label_*_en.png` y `_es.png`.
    fn label(self) -> &'static str {
        match self {
            Self::NewGame => "new_game",
            // En la lista, cada mapa muestra su propio nombre.
            Self::LoadMap | Self::Map(_) => "load_map",
            Self::Settings => "settings",
            Self::Language(lang) => lang.of(("english", "spanish")),
            Self::Commander => "commander",
            Self::Talk(Talk::Always) => "talk_always",
            Self::Talk(Talk::Asked) => "talk_asked",
            Self::Talk(Talk::Never) => "talk_never",
            Self::Back => "back",
            Self::Help => "help",
            Self::Quit => "quit",
            Self::Resume => "resume",
            Self::Restart => "restart",
            Self::MainMenu => "main_menu",
            Self::Yes => "yes",
            Self::No => "no",
        }
    }
}

impl Page {
    /// Las opciones fijas. Las de la lista de mapas dependen de los que haya: ver `Menu::choices`.
    fn choices(self) -> &'static [Choice] {
        match self {
            Self::Main => &[Choice::NewGame, Choice::LoadMap, Choice::Settings, Choice::Help, Choice::Quit],
            Self::Pause => &[Choice::Resume, Choice::Restart, Choice::Settings, Choice::Help, Choice::MainMenu],
            Self::Settings => {
                &[Choice::Language(Lang::English), Choice::Language(Lang::Spanish), Choice::Commander, Choice::Back]
            }
            Self::Commander => &[Choice::Talk(Talk::Always), Choice::Talk(Talk::Asked), Choice::Talk(Talk::Never), Choice::Back],
            Self::Help | Self::Maps => &[],
            Self::Quit | Self::Leave => &[Choice::Yes, Choice::No],
        }
    }

    fn heading(self) -> Option<&'static str> {
        match self {
            Self::Main => None,
            Self::Pause => Some("pause"),
            Self::Maps => Some("load_map"),
            Self::Settings => Some("settings"),
            Self::Commander => Some("commander"),
            Self::Help => Some("help"),
            Self::Quit => Some("ask_quit"),
            Self::Leave => Some("ask_leave"),
        }
    }
}

/// Lo que se decidió en el menú y todavía hay que hacer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Play,
    Resume,
    Restart,
    Title,
    Exit,
}

impl Order {
    /// Si la pantalla se va a negro antes de hacerlo.
    fn fades(self) -> bool {
        matches!(self, Self::Play | Self::Title | Self::Exit)
    }
}

/// Sonido de un botón.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blip {
    Move,
    Accept,
    Back,
}

#[derive(Resource, Debug)]
pub struct Menu {
    /// El mapa puesto: el que se juega con «Nuevo juego».
    map: Map,
    /// El que se eligió y todavía hay que cargar.
    next: Option<Map>,
    /// La lista de mapas, que se lee de nuevo cada vez que se abre, y el primero que se ve.
    maps: Vec<maps::Entry>,
    first: usize,
    library: fn() -> Vec<maps::Entry>,
    /// Las pantallas abiertas, una encima de la otra, con la opción elegida en cada una. Sin ninguna, se está jugando.
    pages: Vec<(Page, usize)>,
    /// Idioma elegido, y cuándo habla el comandante.
    lang: Lang,
    talk: Talk,
    order: Option<Order>,
    /// Lo último que se tocó fue el control.
    pad: bool,
    /// La ayuda muestra el control, y no el teclado.
    help_pad: bool,
    /// El mapa está como recién cargado: la primera partida no necesita reponer nada.
    fresh: bool,
    /// Ya cargó todo.
    ready: bool,
    /// Cuánto tapa el negro, de 0 a 1.
    veil: f32,
    /// Cuadros en negro que faltan, para que la escena se asiente.
    hold: u32,
}

impl Menu {
    fn new(on_title: bool, lang: Lang, map: Map) -> Self {
        let pages = if on_title { vec![(Page::Main, 0)] } else { Vec::new() };
        let veil = if on_title { 1.0 } else { 0.0 };
        Self {
            map,
            next: None,
            maps: Vec::new(),
            first: 0,
            library: maps::library,
            pages,
            lang,
            talk: Talk::default(),
            order: None,
            pad: false,
            help_pad: false,
            fresh: true,
            ready: false,
            veil,
            hold: 0,
        }
    }

    pub fn open(&self) -> bool {
        !self.pages.is_empty()
    }

    /// Si está la presentación, sola o detrás de otra pantalla.
    pub fn on_title(&self) -> bool {
        self.pages.first().is_some_and(|&(page, _)| page == Page::Main)
    }

    fn page(&self) -> Option<Page> {
        self.pages.last().map(|&(page, _)| page)
    }

    fn choices(&self, page: Page) -> Vec<Choice> {
        if page == Page::Maps { maps::choices(self.maps.len()) } else { page.choices().to_vec() }
    }

    fn cursor(&self) -> usize {
        self.pages.last().map_or(0, |&(_, cursor)| cursor)
    }

    fn show(&mut self, page: Page) {
        if page == Page::Maps {
            self.maps = (self.library)();
        }
        let cursor = match page {
            // En las preguntas viene elegido el «No»: un toque de más no hace perder nada.
            Page::Quit | Page::Leave => 1,
            Page::Settings => self.lang as usize,
            Page::Commander => self.talk as usize,
            // Viene marcado el que está puesto.
            Page::Maps => self.maps.iter().position(|entry| entry.map.as_ref() == Ok(&self.map)).unwrap_or(0),
            _ => 0,
        };
        self.pages.push((page, cursor));
        if page == Page::Help {
            self.help_pad = self.pad;
        }
        self.first = 0;
        self.follow();
    }

    /// Corre la lista de mapas para que se vea el elegido.
    fn follow(&mut self) {
        if self.page() == Some(Page::Maps) {
            self.first = maps::scroll(self.first, self.cursor(), self.maps.len());
        }
    }

    /// Pasa a otra opción. Después de la última viene la primera.
    fn step(&mut self, way: i32) -> Option<Blip> {
        let page = self.page().filter(|_| self.order.is_none())?;
        let count = self.choices(page).len();
        if count == 0 || way == 0 {
            return None;
        }
        let (_, cursor) = self.pages.last_mut()?;
        *cursor = (*cursor as i32 + way).rem_euclid(count as i32) as usize;
        self.follow();
        Some(Blip::Move)
    }

    /// Lo mismo con la rueda, que se detiene en las puntas.
    fn roll(&mut self, way: i32) -> Option<Blip> {
        let last = self.maps.len() as i32;
        let cursor = self.cursor() as i32;
        self.step((cursor + way).clamp(0, last) - cursor)
    }

    /// Elige la opción que está bajo el mouse.
    fn point(&mut self, index: usize) -> Option<Blip> {
        let (_, cursor) = self.pages.last_mut().filter(|(_, cursor)| *cursor != index && self.order.is_none())?;
        *cursor = index;
        Some(Blip::Move)
    }

    fn accept(&mut self) -> Option<Blip> {
        let &(page, cursor) = self.pages.last().filter(|_| self.order.is_none())?;
        match self.choices(page).get(cursor)? {
            Choice::NewGame => self.order = Some(Order::Play),
            Choice::LoadMap => self.show(Page::Maps),
            Choice::Map(index) => {
                // Uno que no se entiende no se puede elegir: la lista dice por qué.
                let map = self.maps.get(*index)?.map.as_ref().ok()?;
                self.next = (*map != self.map).then(|| map.clone());
                self.order = Some(Order::Play);
            }
            Choice::Resume => self.order = Some(Order::Resume),
            Choice::Restart => self.order = Some(Order::Restart),
            Choice::Settings => self.show(Page::Settings),
            // Se queda en la pantalla, que ya aparece en ese idioma.
            Choice::Language(lang) => self.lang = *lang,
            Choice::Commander => self.show(Page::Commander),
            Choice::Talk(talk) => self.talk = *talk,
            Choice::Help => self.show(Page::Help),
            Choice::Quit => self.show(Page::Quit),
            Choice::MainMenu => self.show(Page::Leave),
            Choice::Yes => self.order = Some(if page == Page::Quit { Order::Exit } else { Order::Title }),
            Choice::No | Choice::Back => return self.back(),
        }
        Some(Blip::Accept)
    }

    fn back(&mut self) -> Option<Blip> {
        let page = self.page().filter(|_| self.order.is_none())?;
        match page {
            Page::Main => self.show(Page::Quit),
            Page::Pause => self.order = Some(Order::Resume),
            Page::Maps | Page::Settings | Page::Commander | Page::Help | Page::Quit | Page::Leave => _ = self.pages.pop(),
        }
        Some(Blip::Back)
    }
}

/// Se está jugando: no hay ningún menú abierto.
pub fn playing(menu: Option<Res<Menu>>) -> bool {
    menu.is_none_or(|menu| !menu.open())
}

/// Lo que hace un clic en una parte de la pantalla.
#[derive(Component, Clone, Copy, Debug)]
enum Press {
    Choice(usize),
    /// Muestra el control o el teclado.
    Tab(bool),
    Back,
}

pub struct MenuPlugin {
    /// Empieza en la presentación. Si no, directamente en el mapa.
    pub on_title: bool,
    /// Lo maneja un guion: no captura el mouse, que lo puede estar usando alguien.
    pub scripted: bool,
}

/// Lo maneja un guion.
#[derive(Resource)]
struct Scripted(bool);

/// Programas de la placa de video que todavía se están preparando.
#[derive(Resource, Default)]
struct Compiling(usize);

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        let lang = app.world().get_resource::<Lang>().copied().unwrap_or_default();
        let map = app.world().resource::<Scenario>().0.clone();
        let talk = app.world().get_resource::<Talk>().copied().unwrap_or_default();
        app.insert_resource(Menu { talk, ..Menu::new(self.on_title, lang, map) })
            .insert_resource(Scripted(self.scripted))
            .init_resource::<Compiling>()
            .add_message::<Blip>()
            .add_systems(Startup, |menu: Res<Menu>, mut time: ResMut<Time<Virtual>>| {
                if menu.open() {
                    time.pause();
                }
            })
            .add_systems(Update, (watch_loading, steer, change_settings, carry_out).chain())
            .add_plugins(view::ViewPlugin);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(ExtractSchedule, |mut main: ResMut<MainWorld>, cache: Res<PipelineCache>| {
                if let Some(mut compiling) = main.get_resource_mut::<Compiling>() {
                    compiling.0 = cache.waiting_pipelines().count();
                }
            });
        }
    }
}

/// Cuadros seguidos sin nada pendiente que hacen falta para dar por terminada la carga.
const QUIET: u32 = 40;
/// Segundos después de los que se entra igual, por si algún modelo no carga nunca.
const PATIENCE: f32 = 40.0;

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn watch_loading(
    time: Res<Time<Real>>,
    assets: Res<AssetServer>,
    compiling: Res<Compiling>,
    models: Res<Models>,
    materials: Res<TankMaterials>,
    looks: Res<Assets<StandardMaterial>>,
    travel: Travel,
    mut quiet: Local<u32>,
    mut waited: Local<f32>,
    mut menu: ResMut<Menu>,
) {
    if menu.ready {
        (*quiet, *waited) = (0, 0.0);
        return;
    }
    *waited += time.delta_secs();
    if travel.under_way() {
        *quiet = 0;
        return;
    }
    let still = compiling.0 == 0 && models.loaded(&assets) && materials.loaded(&assets, &looks);
    *quiet = if still { *quiet + 1 } else { 0 };
    if *quiet > QUIET || *waited > PATIENCE {
        info!("todo cargado en {:.1} s", *waited);
        menu.ready = true;
    }
}

/// Segundos hasta que se repite el paso al mantener una dirección, y entre repeticiones.
const STEP_WAIT: f32 = 0.42;
const STEP_REPEAT: f32 = 0.13;

/// Dirección mantenida, para que el cursor siga solo.
#[derive(Default)]
struct Held {
    way: i32,
    left: f32,
}

impl Held {
    fn step(&mut self, way: i32, dt: f32) -> i32 {
        if way != self.way {
            *self = Self { way, left: STEP_WAIT };
            return way;
        }
        self.left -= dt;
        if way != 0 && self.left <= 0.0 {
            self.left += STEP_REPEAT;
            return way;
        }
        0
    }
}

/// Lo que giró la rueda, o se deslizaron dos dedos, y todavía no completa un renglón.
#[derive(Default)]
struct Rolling(f32);

impl Rolling {
    fn turn(&mut self, wheel: &AccumulatedMouseScroll) -> Option<i32> {
        self.0 -= match wheel.unit {
            MouseScrollUnit::Line => wheel.delta.y,
            MouseScrollUnit::Pixel => wheel.delta.y / 40.0,
        };
        let rows = self.0.trunc();
        self.0 -= rows;
        (rows != 0.0).then_some(rows as i32)
    }
}

/// Lee teclado, mouse y control, y abre la pausa.
#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn steer(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    wheel: Res<AccumulatedMouseScroll>,
    gamepads: Query<&Gamepad>,
    window: Single<&Window, With<PrimaryWindow>>,
    parts: Query<(&Press, &ComputedNode, &UiGlobalTransform)>,
    mission: Option<Res<Mission>>,
    mut held: Local<Held>,
    mut rolling: Local<Rolling>,
    mut tapping: Local<Option<f32>>,
    mut menu: ResMut<Menu>,
    mut blips: MessageWriter<Blip>,
) {
    let tapped = |button| gamepads.iter().any(|gamepad| gamepad.just_pressed(button));
    let pressed = |button| gamepads.iter().any(|gamepad| gamepad.pressed(button));
    let stick = gamepads.iter().map(|gamepad| gamepad.left_stick().y + gamepad.right_stick().y).sum::<f32>();

    if !menu.open() {
        *held = Held::default();
        // Un toque de Menú abre la pausa al soltarlo: mantenerlo empieza de nuevo, y tras ganar también lo hace un toque.
        let over = mission.is_some_and(|mission| mission.over());
        if tapped(GamepadButton::Start) {
            *tapping = (!over).then(|| time.elapsed_secs());
        }
        let released = if pressed(GamepadButton::Start) { None } else { tapping.take() };
        let tap = released.is_some_and(|since| time.elapsed_secs() - since < RESTART_HOLD);
        if keys.just_pressed(KeyCode::Escape) || tap {
            menu.pad = tap;
            menu.show(Page::Pause);
            blips.write(Blip::Accept);
        }
        return;
    }

    let used_pad = stick.abs() > 0.5 || gamepads.iter().any(|gamepad| gamepad.get_just_pressed().next().is_some());
    let used_keys = keys.get_just_pressed().next().is_some() || buttons.get_just_pressed().next().is_some();
    let moved = motion.delta.length_squared() > 4.0;
    if used_pad != (used_keys || moved) && menu.pad != used_pad {
        menu.pad = used_pad;
    }

    if menu.page() == Some(Page::Help) {
        let swap = keys.just_pressed(KeyCode::Tab) || tapped(GamepadButton::North);
        // Tocar un aparato muestra ese aparato.
        let wanted = if swap {
            !menu.help_pad
        } else if used_pad {
            true
        } else {
            menu.help_pad && keys.get_just_pressed().next().is_none()
        };
        if wanted != menu.help_pad {
            menu.help_pad = wanted;
            blips.write(Blip::Move);
        }
    }

    let up = keys.pressed(KeyCode::ArrowUp) || keys.pressed(KeyCode::KeyW) || pressed(GamepadButton::DPadUp) || stick > 0.5;
    let down =
        keys.pressed(KeyCode::ArrowDown) || keys.pressed(KeyCode::KeyS) || pressed(GamepadButton::DPadDown) || stick < -0.5;
    let way = held.step(down as i32 - up as i32, time.delta_secs());
    let mut blip = menu.step(way);
    if menu.page() == Some(Page::Maps) {
        blip = blip.or_else(|| rolling.turn(&wheel).and_then(|way| menu.roll(way)));
    }

    let pointer = window.physical_cursor_position().filter(|_| moved || buttons.just_pressed(MouseButton::Left));
    let under = pointer.and_then(|at| parts.iter().find(|(_, node, place)| node.contains_point(**place, at)));
    if let Some((press, ..)) = under {
        let click = buttons.just_pressed(MouseButton::Left);
        blip = match *press {
            Press::Choice(index) => {
                let moved = menu.point(index);
                if click { menu.accept() } else { moved }
            }
            Press::Tab(pad) if click && menu.help_pad != pad => {
                menu.help_pad = pad;
                Some(Blip::Move)
            }
            Press::Back if click => menu.back(),
            _ => None,
        };
    } else if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]) || tapped(GamepadButton::South) {
        blip = menu.accept();
    } else if keys.just_pressed(KeyCode::Escape)
        || tapped(GamepadButton::East)
        || (tapped(GamepadButton::Start) && menu.page() == Some(Page::Pause))
    {
        blip = menu.back();
    }
    if let Some(blip) = blip {
        blips.write(blip);
    }
}

fn change_settings(menu: Res<Menu>, mut lang: ResMut<Lang>, talk: Option<ResMut<Talk>>) {
    lang.set_if_neq(menu.lang);
    if let Some(mut talk) = talk {
        talk.set_if_neq(menu.talk);
    }
}

/// Segundos que tarda en irse a negro y en volver.
const FADE_OUT: f32 = 0.35;
const FADE_IN: f32 = 0.7;
/// Cuadros en negro al cambiar de escena.
const HOLD: u32 = 8;

/// Funde a negro, cumple lo que se eligió y detiene o suelta la partida.
#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn carry_out(
    real: Res<Time<Real>>,
    scripted: Res<Scripted>,
    backdrop: Res<view::Backdrop>,
    assets: Res<AssetServer>,
    mut time: ResMut<Time<Virtual>>,
    mut menu: ResMut<Menu>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut input: ResMut<CameraInput>,
    mut restart: MessageWriter<Restart>,
    mut change: MessageWriter<ChangeMap>,
    mut exit: MessageWriter<AppExit>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut scene: Single<&mut Camera, With<Orbit>>,
) {
    let dt = real.delta_secs().min(0.05);
    if let Some(order) = menu.order {
        if order.fades() {
            menu.veil = (menu.veil + dt / FADE_OUT).min(1.0);
        }
        let dark = !order.fades() || menu.veil == 1.0;
        if dark && let Some(map) = menu.next.take() {
            // Se arma en negro, con el cartel de carga. Los tanques ya quedan puestos.
            change.write(ChangeMap(map.clone()));
            (menu.map, menu.ready, menu.fresh) = (map, false, true);
        }
        if dark && (order != Order::Play || menu.ready) {
            menu.order = None;
            menu.hold = HOLD;
            match order {
                Order::Exit => {
                    menu.order = Some(Order::Exit);
                    exit.write(AppExit::Success);
                }
                Order::Title => menu.pages = vec![(Page::Main, 0)],
                Order::Play | Order::Resume | Order::Restart => {
                    if order == Order::Restart || (order == Order::Play && !menu.fresh) {
                        restart.write(Restart);
                    }
                    menu.fresh = false;
                    menu.pages.clear();
                    // La tecla con la que se eligió no tiene que disparar.
                    keys.reset_all();
                    buttons.reset_all();
                    // Con el control en la mano, el mouse queda libre pero escondido.
                    let grab = !menu.pad && !scripted.0;
                    cursor.grab_mode = if grab { CursorGrabMode::Locked } else { CursorGrabMode::None };
                    cursor.visible = false;
                }
            }
        }
    } else if menu.hold > 0 {
        menu.hold -= 1;
    } else if menu.veil > 0.0 && (!menu.on_title() || assets.is_loaded(&backdrop.0)) {
        menu.veil = (menu.veil - dt / FADE_IN).max(0.0);
    }

    if menu.open() {
        // Lo último que se pidió con el stick no queda girando la cámara.
        *input = CameraInput::default();
        if cursor.grab_mode != CursorGrabMode::None {
            cursor.grab_mode = CursorGrabMode::None;
        }
        if cursor.visible == menu.pad {
            cursor.visible = !menu.pad;
        }
    }
    if time.is_paused() != menu.open() {
        if menu.open() { time.pause() } else { time.unpause() }
    }
    // Detrás de la presentación, el mapa se dibuja solo mientras carga: así se prepara todo y después no gasta.
    let drawn = !menu.on_title() || !menu.ready;
    if scene.is_active != drawn {
        scene.is_active = drawn;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title() -> Menu {
        Menu { library: || maps::sample(&["Kasserine", "", "Gafsa"]), ..Menu::new(true, Lang::English, Map::demo()) }
    }

    #[test]
    fn the_title_starts_a_game_and_asks_before_leaving() {
        let mut menu = title();
        assert!(menu.open() && menu.on_title());
        assert_eq!(menu.step(-1), Some(Blip::Move));
        assert_eq!(menu.accept(), Some(Blip::Accept));
        assert_eq!(menu.page(), Some(Page::Quit));
        // Aceptar sin mirar no cierra el juego.
        assert_eq!(menu.accept(), Some(Blip::Back));
        assert_eq!((menu.page(), menu.order), (Some(Page::Main), None));
        menu.accept();
        menu.step(1);
        menu.accept();
        assert_eq!(menu.order, Some(Order::Exit));

        let mut menu = title();
        menu.accept();
        assert_eq!(menu.order, Some(Order::Play));
        // Mientras se va a negro no atiende nada más.
        assert_eq!((menu.step(1), menu.back(), menu.accept(), menu.point(2)), (None, None, None, None));
    }

    #[test]
    fn the_language_is_chosen_in_the_settings() {
        let mut menu = title();
        menu.step(2);
        menu.accept();
        assert_eq!((menu.page(), menu.cursor()), (Some(Page::Settings), 0));
        menu.step(1);
        assert_eq!(menu.accept(), Some(Blip::Accept));
        assert_eq!((menu.lang, menu.page()), (Lang::Spanish, Some(Page::Settings)));
        menu.step(2);
        assert_eq!(menu.accept(), Some(Blip::Back));
        assert_eq!((menu.page(), menu.cursor()), (Some(Page::Main), 2));
        // Al volver a entrar, viene marcado el que se usa.
        menu.accept();
        assert_eq!(menu.cursor(), 1);
    }

    #[test]
    fn the_commander_can_be_silenced_from_the_pause() {
        let mut menu = Menu::new(false, Lang::English, Map::demo());
        menu.show(Page::Pause);
        menu.point(2);
        menu.accept();
        menu.point(2);
        menu.accept();
        // Viene marcado cómo está.
        assert_eq!((menu.page(), menu.cursor(), menu.talk), (Some(Page::Commander), 0, Talk::Always));
        menu.step(2);
        assert_eq!(menu.accept(), Some(Blip::Accept));
        assert_eq!((menu.page(), menu.talk), (Some(Page::Commander), Talk::Never));
        menu.back();
        menu.accept();
        assert_eq!(menu.cursor(), 2);
        menu.back();
        menu.back();
        assert_eq!(menu.page(), Some(Page::Pause));
    }

    #[test]
    fn a_map_is_chosen_from_the_list() {
        let mut menu = title();
        menu.step(1);
        menu.accept();
        // Viene marcado el que está puesto, y elegirlo no carga nada.
        assert_eq!((menu.page(), menu.cursor(), menu.maps.len()), (Some(Page::Maps), 0, 4));
        menu.accept();
        assert!(menu.next.is_none() && menu.order == Some(Order::Play));

        let mut menu = title();
        menu.show(Page::Maps);
        menu.roll(2);
        assert_eq!((menu.accept(), menu.order), (None, None), "ese archivo está roto");
        menu.roll(1);
        assert_eq!(menu.accept(), Some(Blip::Accept));
        assert_eq!((menu.next.as_ref().map(|map| map.name.as_str()), menu.order), (Some("Gafsa"), Some(Order::Play)));

        let mut menu = title();
        menu.show(Page::Maps);
        // Después del último mapa está «Volver», y la rueda no da la vuelta.
        menu.roll(9);
        assert_eq!((menu.cursor(), menu.roll(1)), (4, None));
        assert_eq!((menu.accept(), menu.page()), (Some(Blip::Back), Some(Page::Main)));
    }

    #[test]
    fn escape_goes_back_one_page_at_a_time() {
        let mut menu = Menu::new(false, Lang::English, Map::demo());
        assert!(!menu.open());
        menu.show(Page::Pause);
        menu.point(4);
        menu.accept();
        assert_eq!(menu.page(), Some(Page::Leave));
        menu.back();
        assert_eq!((menu.page(), menu.cursor()), (Some(Page::Pause), 4));
        menu.point(3);
        menu.accept();
        assert_eq!(menu.page(), Some(Page::Help));
        assert_eq!((menu.step(1), menu.accept()), (None, None));
        menu.back();
        menu.back();
        assert_eq!(menu.order, Some(Order::Resume));
        assert!(!menu.on_title());
    }

    #[test]
    fn holding_a_direction_repeats_after_a_while() {
        let mut held = Held::default();
        let steps: Vec<i32> = (0..60).map(|_| held.step(1, 1.0 / 60.0)).collect();
        assert_eq!(steps[0], 1);
        assert!(steps[1..24].iter().all(|&step| step == 0));
        assert!((4..=6).contains(&steps.iter().sum::<i32>()));
        assert_eq!(held.step(0, 0.1), 0);
        assert_eq!(held.step(-1, 0.1), -1);
    }
}
