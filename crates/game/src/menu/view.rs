//! Lo que se ve del menú: el fondo, el nombre del juego y las opciones.
//!
//! Todo se mide en centésimas partes del alto de la pantalla, así se ve igual en cualquier ventana.

use bevy::{camera::ClearColorConfig, core_pipeline::tonemapping::Tonemapping, prelude::*, window::PrimaryWindow};

use super::{
    Choice, Menu, Page, Press, help,
    maps::{self, MapName},
};
use crate::{commander::Talk, lang::Lang};

/// Alto de la pantalla en las unidades del diseño.
const DESIGN: f32 = 900.0;
/// Las palabras dibujadas: `textures/menu/label_*_en.png` y `_es.png`.
const LABELS: [&str; 22] = [
    "new_game",
    "load_map",
    "settings",
    "language",
    "english",
    "spanish",
    "commander",
    "talk_always",
    "talk_asked",
    "talk_never",
    "back",
    "help",
    "quit",
    "resume",
    "restart",
    "main_menu",
    "yes",
    "no",
    "ask_quit",
    "ask_leave",
    "pause",
    "loading",
];
/// Medidas de las imágenes, en píxeles.
const BACKDROP: Vec2 = Vec2::new(1920.0, 1200.0);
const TITLE: Vec2 = Vec2::new(1499.0, 462.0);

pub const CREAM: Color = Color::srgb(0.96, 0.90, 0.78);
pub const AMBER: Color = Color::srgb(1.0, 0.74, 0.28);

/// Una medida del diseño.
pub fn u(value: f32) -> Val {
    vh(value * 100.0 / DESIGN)
}

/// Texto con la letra del sistema.
pub fn words(text: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(text), font(size), TextColor(color), TextLayout::no_wrap())
}

pub fn font(size: f32) -> TextFont {
    TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Vh(size * 100.0 / DESIGN))
}

/// Ubicación fija, desde arriba a la izquierda.
pub fn at(x: f32, y: f32) -> Node {
    Node { position_type: PositionType::Absolute, left: u(x), top: u(y), ..default() }
}

/// La imagen de fondo.
#[derive(Resource)]
pub struct Backdrop(pub Handle<Image>);

/// Las mantiene en memoria, para que al cambiar de pantalla o de idioma estén en el acto.
#[derive(Resource)]
struct Kept(#[expect(dead_code, reason = "solo las mantiene en memoria")] Vec<Handle<Image>>);

#[derive(Component)]
struct Picture;
/// Oscurece lo que hay detrás del menú, según la pantalla.
#[derive(Component)]
struct Shade;
/// Donde va el contenido de cada pantalla.
#[derive(Component)]
struct Stage;
#[derive(Component)]
struct Veil;
#[derive(Component)]
struct Waiting;
#[derive(Component)]
struct MenuCamera;

/// Una opción: su lugar en la lista y cuánto está iluminada, de 0 a 1.
#[derive(Component)]
pub struct Item {
    pub index: usize,
    pub glow: f32,
}
#[derive(Component)]
struct ItemLabel(usize);

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        let assets = app.world().resource::<AssetServer>();
        let backdrop = assets.load("textures/menu/background.png");
        let labels = LABELS.iter().flat_map(|name| Lang::ALL.map(|lang| assets.load(label_file(name, lang)))).collect();
        app.insert_resource(Backdrop(backdrop)).insert_resource(Kept(labels)).add_systems(Startup, build).add_systems(
            Update,
            (change_page, name_waiting.run_if(resource_changed::<Lang>), (drift, dim, light_items, help::light_lamps))
                .chain()
                .after(super::carry_out),
        );
    }
}

fn whole() -> Node {
    Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() }
}

fn build(mut commands: Commands, backdrop: Res<Backdrop>) {
    let camera = commands
        .spawn((
            MenuCamera,
            Camera2d,
            // Por encima de la escena, de la que agranda la imagen y de los indicadores.
            Camera { order: 10, clear_color: ClearColorConfig::Custom(Color::NONE), ..default() },
            Msaa::Off,
            Tonemapping::None,
        ))
        .id();
    commands.spawn((Name::new("Menú"), UiTargetCamera(camera), GlobalZIndex(1000), whole())).with_children(|root| {
        root.spawn((
            Picture,
            ImageNode { image: backdrop.0.clone(), image_mode: NodeImageMode::Stretch, ..default() },
            Node { position_type: PositionType::Absolute, ..default() },
        ));
        root.spawn((Shade, whole(), BackgroundColor(Color::NONE)));
        root.spawn((Stage, whole()));
        root.spawn((Veil, whole(), BackgroundColor(Color::BLACK))).with_children(|veil| {
            veil.spawn((Waiting, Visibility::Hidden, ImageNode::default(), Node { height: u(40.0), ..corner(56.0) }));
        });
    });
}

/// Abajo a la derecha, a cierta distancia del borde.
fn corner(margin: f32) -> Node {
    Node { position_type: PositionType::Absolute, right: u(margin), bottom: u(margin * 0.75), ..default() }
}

fn label_file(name: &str, lang: Lang) -> String {
    format!("textures/menu/label_{name}_{}.png", lang.code())
}

fn name_waiting(lang: Res<Lang>, assets: Res<AssetServer>, mut waiting: Single<&mut ImageNode, With<Waiting>>) {
    waiting.image = assets.load(label_file("loading", *lang));
}

pub fn picture(assets: &AssetServer, name: &str) -> ImageNode {
    ImageNode::new(assets.load(format!("textures/menu/{name}.png")))
}

/// Una de las palabras dibujadas, con su sombra.
fn label(parent: &mut ChildSpawnerCommands, image: Handle<Image>, height: f32, color: Color, mark: impl Bundle) {
    parent.spawn(Node { height: u(height), ..default() }).with_children(|word| {
        word.spawn((
            ImageNode { image: image.clone(), color: Color::srgba(0.0, 0.0, 0.0, 0.55), ..default() },
            Node { position_type: PositionType::Absolute, left: u(2.5), top: u(3.0), height: u(height), ..default() },
        ));
        word.spawn((ImageNode { image, color, ..default() }, Node { height: u(height), ..default() }, mark));
    });
}

/// Lo que define una pantalla: cuál es, idioma, cuándo habla el comandante, si está la presentación, si se usa el control, qué aparato muestra la ayuda y desde
/// dónde se ve la lista de mapas.
type Shown = (Page, Lang, Talk, bool, bool, bool, usize);

/// Arma la pantalla que corresponde cada vez que cambia.
fn change_page(
    mut commands: Commands,
    menu: Res<Menu>,
    assets: Res<AssetServer>,
    stage: Single<Entity, With<Stage>>,
    mut shown: Local<Option<Shown>>,
) {
    let wanted = menu.page().map(|page| (page, menu.lang, menu.talk, menu.on_title(), menu.pad, menu.help_pad, menu.first));
    if *shown == wanted {
        return;
    }
    *shown = wanted;
    commands.entity(*stage).despawn_related::<Children>();
    let Some((page, lang, talk, on_title, pad, help_pad, _)) = wanted else { return };
    let name = |name: &str| assets.load(label_file(name, lang));
    commands.entity(*stage).with_children(|stage| {
        if page == Page::Help {
            help::spawn(stage, &assets, lang, help_pad);
            return;
        }
        // La lista de mapas ocupa todo el alto.
        if on_title && page != Page::Maps {
            let width = 800.0;
            let node = Node { width: u(width), height: u(width * TITLE.y / TITLE.x), ..at(48.0, 52.0) };
            stage.spawn((picture(&assets, "title"), node));
        }
        if on_title {
            let map = format!("{}: {}", lang.of(("Map", "Mapa")), menu.map.name);
            stage.spawn((words(map, 16.0, CREAM.with_alpha(0.62)), corner(40.0)));
        }
        let top = match page {
            Page::Maps => 122.0,
            _ if on_title => 372.0,
            _ => 250.0,
        };
        let column = Node { flex_direction: FlexDirection::Column, row_gap: u(12.0), ..at(112.0, top) };
        stage.spawn(column).with_children(|column| {
            if let Some(heading) = page.heading() {
                let height = if page == Page::Pause { 88.0 } else { 62.0 };
                label(column, name(heading), height, CREAM, ());
                if page == Page::Settings {
                    label(column, name("language"), 40.0, CREAM.with_alpha(0.62), ());
                } else {
                    column.spawn(Node { height: u(10.0), ..default() });
                }
            }
            if page == Page::Maps {
                maps::spawn(column, &menu, &assets, lang);
            }
            for (index, choice) in menu.choices(page).iter().enumerate() {
                if matches!(choice, Choice::Map(_)) {
                    continue;
                }
                let row = Node { height: u(62.0), align_items: AlignItems::Center, ..default() };
                column
                    .spawn((Item { index, glow: (index == menu.cursor()) as u32 as f32 }, Press::Choice(index), row))
                    .with_children(|row| {
                        label(row, name(choice.label()), 58.0, CREAM, ItemLabel(index));
                        if [Choice::Language(lang), Choice::Talk(talk)].contains(choice) {
                            // El que se está usando.
                            let node = Node { height: u(30.0), margin: UiRect::left(u(16.0)), ..default() };
                            row.spawn((picture(&assets, "check").with_color(AMBER), node));
                        }
                    });
            }
        });
        let back = lang.of(if page == Page::Main { ("quit", "salir") } else { ("back", "volver") });
        let hint = match pad {
            true => lang.of((format!("A: select     B: {back}"), format!("A: elegir     B: {back}"))),
            false => lang.of((
                format!("Arrows or mouse, and Enter: select     Esc: {back}"),
                format!("Flechas o mouse, y Enter: elegir     Esc: {back}"),
            )),
        };
        let node = Node { position_type: PositionType::Absolute, left: u(112.0), bottom: u(30.0), ..default() };
        stage.spawn((words(hint, 15.0, CREAM.with_alpha(0.62)), node));
    });
}

/// El fondo llena la pantalla y se mueve apenas, como si la cámara respirara.
fn drift(
    time: Res<Time<Real>>,
    menu: Res<Menu>,
    window: Single<&Window, With<PrimaryWindow>>,
    picture: Single<(&mut Node, &mut Visibility), With<Picture>>,
    mut camera: Single<&mut Camera, With<MenuCamera>>,
) {
    let active = menu.open() || menu.veil > 0.0;
    if camera.is_active != active {
        camera.is_active = active;
    }
    let (mut node, mut visibility) = picture.into_inner();
    visibility.set_if_neq(if menu.on_title() { Visibility::Inherited } else { Visibility::Hidden });
    if !menu.on_title() {
        return;
    }
    let t = time.elapsed_secs();
    let screen = window.size();
    let zoom = 1.055 + 0.020 * (t * 0.11).sin();
    let size = BACKDROP * (screen / BACKDROP).max_element() * zoom;
    // Nunca se corre más de lo que sobra de cada lado.
    let spare = (size - screen) / 2.0;
    let sway = Vec2::new((t * 0.075).sin(), 0.5 * (t * 0.093 + 1.0).sin()) * 0.7 * spare.min_element();
    let corner = sway - spare;
    (node.width, node.height, node.left, node.top) = (px(size.x), px(size.y), px(corner.x), px(corner.y));
}

fn dim(
    time: Res<Time<Real>>,
    menu: Res<Menu>,
    mut shade: Single<&mut BackgroundColor, (With<Shade>, Without<Veil>)>,
    mut veil: Single<&mut BackgroundColor, (With<Veil>, Without<Shade>)>,
    waiting: Single<(&mut ImageNode, &mut Visibility), With<Waiting>>,
    mut level: Local<f32>,
) {
    let wanted = match menu.page() {
        None | Some(Page::Main) => 0.0,
        Some(Page::Help) => 0.80,
        Some(Page::Quit | Page::Settings | Page::Commander) => 0.35,
        // Los nombres van en letra chica, sobre el paisaje.
        Some(Page::Maps) => 0.62,
        Some(Page::Pause | Page::Leave) => 0.55,
    };
    *level += (wanted - *level) * (1.0 - (-time.delta_secs() * 12.0).exp());
    shade.0 = Color::srgba(0.02, 0.012, 0.008, *level);
    veil.0 = Color::srgba(0.0, 0.0, 0.0, menu.veil);
    let (mut image, mut visibility) = waiting.into_inner();
    let loading = menu.order.is_some() && !menu.ready && menu.veil == 1.0;
    visibility.set_if_neq(if loading { Visibility::Inherited } else { Visibility::Hidden });
    image.color = CREAM.with_alpha(0.6 + 0.3 * (time.elapsed_secs() * 3.0).sin());
}

fn light_items(
    time: Res<Time<Real>>,
    menu: Res<Menu>,
    mut items: Query<(&mut Item, &mut Node)>,
    mut words: Query<(&ItemLabel, &mut ImageNode)>,
    mut names: Query<(&MapName, &mut TextColor)>,
) {
    let ease = 1.0 - (-time.delta_secs() * 14.0).exp();
    for (mut item, mut row) in &mut items {
        let wanted = (item.index == menu.cursor()) as u32 as f32;
        item.glow += (wanted - item.glow) * ease;
        let glow = item.glow;
        for (_, mut image) in words.iter_mut().filter(|(label, _)| label.0 == item.index) {
            image.color = CREAM.with_alpha(0.86).mix(&AMBER, glow);
        }
        for (name, mut color) in names.iter_mut().filter(|(name, _)| name.index == item.index) {
            color.0 = CREAM.with_alpha(0.86).mix(&AMBER, glow).with_alpha(name.fade);
        }
        // La elegida se corre un poco a la derecha.
        row.padding.left = u(16.0 * glow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada palabra que nombra el menú está dibujada en los dos idiomas.
    #[test]
    fn every_label_is_drawn_in_both_languages() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/");
        for file in LABELS.iter().flat_map(|name| Lang::ALL.map(|lang| label_file(name, lang))) {
            assert!(std::path::Path::new(folder).join(&file).exists(), "falta {file}");
        }
        for page in [Page::Main, Page::Pause, Page::Maps, Page::Settings, Page::Commander, Page::Help, Page::Quit, Page::Leave] {
            let choices = page.choices().iter().map(|choice| choice.label());
            for name in choices.chain(page.heading()) {
                assert!(LABELS.contains(&name), "{name}");
            }
        }
    }
}
