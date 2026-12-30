//! La ayuda: el contorno del control, del teclado y del mouse, en gris y sin relleno, y qué hace cada cosa.
//!
//! Lo que se usa lleva el color de su tema, igual en las dos pantallas. Al apretar un botón o una tecla, se rellena en el dibujo.
//! Lo que dice acá tiene que coincidir con `controls.rs`.

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    platform::collections::HashMap,
    prelude::*,
};

use super::{
    Press,
    view::{AMBER, CREAM, at, font, u, words},
};
use crate::lang::{Lang, Pair};

/// Gris de los contornos, y tinta de lo que va sobre un relleno.
const GRAY: Color = Color::srgb(0.58, 0.58, 0.58);
const DARK: Color = Color::srgb(0.08, 0.06, 0.05);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Topic {
    Drive,
    View,
    Fire,
    Ammo,
    Sight,
    Game,
    Map,
}

impl Topic {
    fn color(self) -> Color {
        match self {
            Self::Drive => Color::srgb(0.97, 0.70, 0.27),
            Self::View => Color::srgb(0.40, 0.70, 0.95),
            Self::Fire => Color::srgb(0.95, 0.40, 0.31),
            Self::Ammo => Color::srgb(0.52, 0.80, 0.46),
            Self::Sight => Color::srgb(0.71, 0.58, 0.97),
            Self::Game => Color::srgb(0.88, 0.86, 0.82),
            Self::Map => Color::srgb(0.36, 0.82, 0.76),
        }
    }

    fn name(self) -> Pair {
        match self {
            Self::Drive => ("DRIVING", "MANEJAR"),
            Self::View => ("CAMERA AND TURRET", "CÁMARA Y TORRETA"),
            Self::Fire => ("FIRING", "DISPARAR"),
            Self::Ammo => ("AMMUNITION", "MUNICIÓN"),
            Self::Sight => ("GUNSIGHT AND BINOCULARS", "MIRA Y BINOCULARES"),
            Self::Game => ("GAME", "PARTIDA"),
            Self::Map => ("MAP, RADAR AND COMMANDER", "MAPA, RADAR Y COMANDANTE"),
        }
    }
}

/// Lo que enciende una parte del dibujo.
#[derive(Clone, Copy, Debug)]
enum Trigger {
    Key(KeyCode),
    Click(MouseButton),
    Wheel,
    Motion,
    Pad(GamepadButton),
    LeftStick,
    RightStick,
    Cross,
}

/// Qué le pasa a una parte del dibujo al encenderse.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Glow {
    /// Aparece: es un relleno.
    Fill,
    /// Se oscurece: es lo que va escrito encima.
    Ink,
}

/// Parte del dibujo que se ilumina.
#[derive(Component, Clone, Copy)]
pub struct Lamp {
    trigger: Trigger,
    style: Glow,
    color: Color,
    glow: f32,
}

/// Una tecla: ancho, lo que dice, su código y su tema.
struct Cap(f32, &'static str, KeyCode, Option<Topic>);

const fn off(width: f32) -> Cap {
    Cap(width, "", KeyCode::Fn, None)
}

/// Lugar vacío entre teclas.
const fn gap(width: f32) -> Cap {
    Cap(-width, "", KeyCode::Fn, None)
}

const fn key(width: f32, legend: &'static str, code: KeyCode, topic: Topic) -> Cap {
    Cap(width, legend, code, Some(topic))
}

#[rustfmt::skip]
const ROWS: [&[Cap]; 6] = [
    &[
        key(1.0, "Esc", KeyCode::Escape, Topic::Game), gap(0.6), off(1.0), off(1.0), off(1.0), off(1.0), gap(0.7),
        key(1.0, "F5", KeyCode::F5, Topic::Game), off(1.0), off(1.0), off(1.0), gap(0.7), off(1.0), off(1.0), off(1.0), off(1.0),
    ],
    &[
        off(1.0), key(1.0, "1", KeyCode::Digit1, Topic::Ammo), key(1.0, "2", KeyCode::Digit2, Topic::Ammo),
        key(1.0, "3", KeyCode::Digit3, Topic::Ammo), key(1.0, "4", KeyCode::Digit4, Topic::Ammo), off(1.0), off(1.0), off(1.0),
        off(1.0), off(1.0), off(1.0), off(1.0), off(1.0), key(2.0, "Backspace", KeyCode::Backspace, Topic::Drive),
    ],
    &[
        off(1.5), key(1.0, "Q", KeyCode::KeyQ, Topic::Sight), key(1.0, "W", KeyCode::KeyW, Topic::Drive), off(1.0),
        key(1.0, "R", KeyCode::KeyR, Topic::Ammo), key(1.0, "T", KeyCode::KeyT, Topic::Map), off(1.0), off(1.0), off(1.0), off(1.0),
        off(1.0), off(1.0), off(1.0),
        off(1.5),
    ],
    &[
        off(1.75), key(1.0, "A", KeyCode::KeyA, Topic::Drive), key(1.0, "S", KeyCode::KeyS, Topic::Drive),
        key(1.0, "D", KeyCode::KeyD, Topic::Drive), key(1.0, "F", KeyCode::KeyF, Topic::Fire),
        key(1.0, "G", KeyCode::KeyG, Topic::Game), key(1.0, "H", KeyCode::KeyH, Topic::Game), off(1.0), off(1.0), off(1.0),
        off(1.0), off(1.0), off(2.25),
    ],
    &[
        off(2.25), key(1.0, "Z", KeyCode::KeyZ, Topic::Sight), key(1.0, "X", KeyCode::KeyX, Topic::Sight),
        key(1.0, "C", KeyCode::KeyC, Topic::View), off(1.0),
        key(1.0, "B", KeyCode::KeyB, Topic::Sight), key(1.0, "N", KeyCode::KeyN, Topic::Map),
        key(1.0, "M", KeyCode::KeyM, Topic::Map), off(1.0), off(1.0), off(1.0), off(2.75),
        gap(1.4), key(1.0, "↑", KeyCode::ArrowUp, Topic::View),
    ],
    &[
        off(1.25), off(1.25), off(1.25), key(6.25, "Space", KeyCode::Space, Topic::Fire), off(1.25), off(1.25), off(1.25),
        off(1.25), gap(0.4), key(1.0, "←", KeyCode::ArrowLeft, Topic::View), key(1.0, "↓", KeyCode::ArrowDown, Topic::View),
        key(1.0, "→", KeyCode::ArrowRight, Topic::View),
    ],
];

/// Lo que dice una tecla.
fn legend(name: &'static str, lang: Lang) -> &'static str {
    match name {
        "Backspace" => lang.of(("Backspace", "Retroceso")),
        "Space" => lang.of(("Space", "Espacio")),
        _ => name,
    }
}

/// Una tecla que se llama igual en los dos idiomas.
const fn same(key: &'static str) -> Pair {
    (key, key)
}

/// Qué hace cada tecla, por tema.
const NOTES: [(Topic, &[(Pair, Pair)]); 7] = [
    (
        Topic::Drive,
        &[
            (same("W"), ("forward", "avanzar")),
            (same("S"), ("brake; hold it to reverse", "frenar; si se mantiene, retroceder")),
            (same("A  D"), ("turn", "girar")),
            (("Backspace", "Retroceso"), ("set upright if you roll over", "enderezar el tanque si volcó")),
        ],
    ),
    (
        Topic::View,
        &[
            (("Mouse or arrows", "Mouse o flechas"), ("look around and aim", "girar la cámara y apuntar")),
            (same("C"), ("camera back in place, or zoom", "cámara a su lugar, o aumento")),
        ],
    ),
    (
        Topic::Fire,
        &[
            (("Left click or Space", "Clic izquierdo o Espacio"), ("fire what is selected", "disparar lo elegido")),
            (same("F"), ("machine gun, without selecting it", "ametralladora, sin elegirla")),
        ],
    ),
    (
        Topic::Ammo,
        &[
            (same("1  2"), ("armor-piercing, both kinds", "perforantes, las dos clases")),
            (same("3"), ("high-explosive", "explosiva")),
            (same("4"), ("machine gun", "ametralladora")),
            (same("R"), ("reload", "recargar")),
        ],
    ),
    (
        Topic::Sight,
        &[
            (("Right click or Q", "Clic derecho o Q"), ("gunsight on and off", "entrar a la mira y salir")),
            (same("B"), ("binoculars on and off", "ponerse y sacarse los binoculares")),
            (("Wheel, or Z  X", "Rueda, o Z  X"), ("range or zoom", "distancia o aumento")),
        ],
    ),
    (
        Topic::Game,
        &[
            (same("Esc"), ("pause", "pausa")),
            (same("F5"), ("restart", "empezar de nuevo")),
            (same("G"), ("graphics level", "nivel gráfico")),
            (same("H"), ("show the controls while playing", "ver los controles al jugar")),
        ],
    ),
    (
        Topic::Map,
        &[
            (same("M"), ("minimap on and off", "prender y apagar el minimapa")),
            (same("N"), ("radar on and off", "prender y apagar el radar")),
            (same("T"), ("ask the commander what he sees", "preguntarle al comandante qué ve")),
        ],
    ),
];

/// Un cartel del control: la pieza que señala, de qué lado va, a qué altura del dibujo, y qué dice.
struct Callout {
    part: &'static str,
    trigger: Trigger,
    topic: Topic,
    right: bool,
    height: f32,
    title: Pair,
    detail: Pair,
}

const fn callout(
    part: &'static str,
    trigger: Trigger,
    topic: Topic,
    right: bool,
    height: f32,
    title: Pair,
    detail: Pair,
) -> Callout {
    Callout { part, trigger, topic, right, height, title, detail }
}

/// Hasta esta altura, el cartel va arriba del control y pegado a su línea.
const ABOVE: f32 = 0.0;

/// Lo demás que hace la cruceta.
const CROSS: Pair = (
    "← →  gunsight range\nhold ↑  minimap on and off\nhold ↓  radar on and off",
    "← →  distancia de la mira\nmantener ↑  minimapa sí o no\nmantener ↓  radar sí o no",
);

#[rustfmt::skip]
const CALLOUTS: [Callout; 12] = [
    callout("pad_lt", Trigger::Pad(GamepadButton::LeftTrigger2), Topic::Sight, false, 72.0, ("LT   Gunsight", "LT   Mira"), ("on and off", "entrar y salir")),
    callout("pad_lb", Trigger::Pad(GamepadButton::LeftTrigger), Topic::Sight, false, 194.0, ("LB   Binoculars", "LB   Binoculares"), ("while you hold it", "mientras se mantiene")),
    callout("pad_left_stick", Trigger::LeftStick, Topic::Drive, false, 423.0, ("Drive", "Manejar"), ("forward, reverse and turn", "avanzar, retroceder y girar")),
    callout("pad_cross", Trigger::Cross, Topic::Sight, false, 616.0, ("↑ ↓  Zoom", "↑ ↓  Aumento"), CROSS),
    callout("pad_view", Trigger::Pad(GamepadButton::Select), Topic::Drive, false, -52.0, ("Set the tank upright", "Enderezar el tanque"), same("")),
    callout("pad_menu", Trigger::Pad(GamepadButton::Start), Topic::Game, true, -52.0, ("Pause", "Pausa"), ("hold: restart", "mantener: empezar de nuevo")),
    callout("pad_rt", Trigger::Pad(GamepadButton::RightTrigger2), Topic::Fire, true, 72.0, ("RT   Fire", "RT   Disparar"), ("whatever is selected", "lo que esté elegido")),
    callout("pad_rb", Trigger::Pad(GamepadButton::RightTrigger), Topic::Fire, true, 194.0, ("RB   Machine gun", "RB   Ametralladora"), ("without selecting it", "sin tener que elegirla")),
    callout("pad_y", Trigger::Pad(GamepadButton::North), Topic::Ammo, true, 326.0, ("Next weapon", "Arma siguiente"), ("it loads when you stop on it", "se carga al quedarte en ella")),
    callout("pad_a", Trigger::Pad(GamepadButton::South), Topic::Map, true, 465.0, ("Commander", "Comandante"), ("ask what he sees", "preguntarle qué ve")),
    callout("pad_x", Trigger::Pad(GamepadButton::West), Topic::Ammo, true, 574.0, ("Reload", "Recargar"), same("")),
    callout("pad_right_stick", Trigger::RightStick, Topic::View, true, 650.0, ("Camera and turret", "Cámara y torreta"), ("press it: camera back in place;\ngunsight and binoculars: zoom", "apretarlo: cámara a su lugar;\nmira y binoculares: aumento")),
];

/// Ancho del diseño: lo que entra en la pantalla más angosta.
const WIDTH: f32 = 1440.0;

/// Lugar de una pieza en su dibujo: izquierda, arriba, ancho y alto.
type Place = (f32, f32, f32, f32);

fn parts() -> HashMap<String, Place> {
    ron::from_str(include_str!("../../../../assets/textures/menu/parts.ron")).unwrap_or_else(|error| panic!("parts.ron: {error}"))
}

pub fn spawn(stage: &mut ChildSpawnerCommands, assets: &AssetServer, lang: Lang, pad: bool) {
    let center = Node { width: percent(100), height: percent(100), justify_content: JustifyContent::Center, ..default() };
    stage.spawn(center).with_children(|center| {
        center.spawn(Node { width: u(WIDTH), height: percent(100), ..default() }).with_children(|sheet| {
            tabs(sheet, lang, pad);
            if pad {
                gamepad(sheet, assets, lang)
            } else {
                keyboard(sheet, assets, lang)
            }
            let hint = if pad {
                (
                    "Press a button to light it up     Y: see the keyboard     B: back",
                    "Apretá un botón y se ilumina     Y: ver el teclado     B: volver",
                )
            } else {
                (
                    "Press a key to light it up     Tab: see the controller     Esc: back",
                    "Apretá una tecla y se ilumina     Tab: ver el control     Esc: volver",
                )
            };
            row(sheet, 846.0).with_child(words(lang.of(hint), 16.0, CREAM.with_alpha(0.7)));
        });
    });
}

/// Fila centrada a cierta altura.
fn row<'a>(sheet: &'a mut ChildSpawnerCommands, top: f32) -> EntityCommands<'a> {
    let node = Node { width: percent(100), justify_content: JustifyContent::Center, column_gap: u(12.0), ..at(0.0, top) };
    sheet.spawn(node)
}

fn tabs(sheet: &mut ChildSpawnerCommands, lang: Lang, pad: bool) {
    let shape = Node { padding: UiRect::axes(u(22.0), u(9.0)), border_radius: BorderRadius::all(u(6.0)), ..default() };
    row(sheet, 34.0).with_children(|row| {
        for (name, own) in [(("Xbox controller", "Control de Xbox"), true), (("Keyboard and mouse", "Teclado y mouse"), false)] {
            let (back, ink) =
                if own == pad { (AMBER, Color::srgb(0.10, 0.07, 0.04)) } else { (Color::srgba(1.0, 1.0, 1.0, 0.10), CREAM) };
            row.spawn((Press::Tab(own), shape.clone(), BackgroundColor(back))).with_child(words(lang.of(name), 19.0, ink));
        }
        let back = (Press::Back, shape.clone(), BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.10)));
        row.spawn(back).with_child(words(lang.of(("Back", "Volver")), 19.0, CREAM));
    });
}

/// El contorno de un aparato.
fn drawing(sheet: &mut ChildSpawnerCommands, assets: &AssetServer, name: &str, size: Vec2, corner: Vec2, scale: f32) {
    let node = Node { width: u(size.x * scale), height: u(size.y * scale), ..at(corner.x, corner.y) };
    sheet.spawn((ImageNode::new(assets.load(format!("textures/menu/{name}.png"))).with_color(GRAY), node));
}

/// Una pieza que se usa: su contorno en color y, encima, el relleno que aparece al apretarla.
fn piece(
    sheet: &mut ChildSpawnerCommands,
    assets: &AssetServer,
    (name, (x, y, w, h)): (&str, Place),
    corner: Vec2,
    scale: f32,
    trigger: Trigger,
    color: Color,
) {
    let node = Node { width: u(w * scale), height: u(h * scale), ..at(corner.x + x * scale, corner.y + y * scale) };
    let image = |suffix: &str| ImageNode::new(assets.load(format!("textures/menu/{name}{suffix}.png")));
    sheet.spawn((image("").with_color(color), node.clone()));
    let fill = Lamp { trigger, style: Glow::Fill, color, glow: 0.0 };
    sheet.spawn((image("_fill").with_color(Color::NONE), node, fill));
}

fn gamepad(sheet: &mut ChildSpawnerCommands, assets: &AssetServer, lang: Lang) {
    const SCALE: f32 = 0.56;
    // Las líneas terminan a esta distancia del centro.
    const REACH: f32 = 446.0;
    const SIZE: Vec2 = Vec2::new(1452.0, 940.0);
    let corner = Vec2::new((WIDTH - SIZE.x * SCALE) / 2.0, 232.0);
    drawing(sheet, assets, "gamepad", SIZE, corner, SCALE);
    let parts = parts();
    for callout in &CALLOUTS {
        let part = (callout.part, parts[callout.part]);
        piece(sheet, assets, part, corner, SCALE, callout.trigger, callout.topic.color());
    }
    for callout in &CALLOUTS {
        let (x, y, w, h) = parts[callout.part];
        let color = callout.topic.color();
        let from = corner + Vec2::new(x + w / 2.0, y + h / 2.0) * SCALE;
        let level = corner.y + callout.height * SCALE;
        let above = callout.height < ABOVE;
        let side = if callout.right { 1.0 } else { -1.0 };
        let end = if above { from.x + 26.0 * side } else { WIDTH / 2.0 + REACH * side };
        // Sale del borde de la pieza, no de su centro, para no taparla.
        let start =
            if level == from.y || (level - from.y).abs() < h * SCALE / 2.0 { from.x + side * w * SCALE * 0.5 } else { from.x };
        let line = |left: f32, top: f32, width: f32, height: f32| {
            (Node { width: u(width), height: u(height), ..at(left, top) }, BackgroundColor(color.with_alpha(0.85)))
        };
        const THICK: f32 = 2.0;
        sheet.spawn(line(start.min(end), level - THICK / 2.0, (end - start).abs(), THICK));
        if start == from.x {
            let rim = from.y + (level - from.y).signum() * h * SCALE * 0.5;
            sheet.spawn(line(from.x - THICK / 2.0, level.min(rim), THICK, (level - rim).abs()));
        }
        // El cartel, del lado de afuera y con el título a la altura de la línea.
        let mut node = Node { flex_direction: FlexDirection::Column, row_gap: u(3.0), ..at(end + 12.0, level - 13.0) };
        if !callout.right {
            (node.left, node.right, node.align_items) = (auto(), u(WIDTH - end + 12.0), AlignItems::End);
        }
        sheet.spawn(node).with_children(|sign| {
            sign.spawn(words(lang.of(callout.title), 21.0, color));
            for line in lang.of(callout.detail).lines() {
                sign.spawn(words(line, 17.0, CREAM.with_alpha(0.85)));
            }
        });
    }
}

fn keyboard(sheet: &mut ChildSpawnerCommands, assets: &AssetServer, lang: Lang) {
    const UNIT: f32 = 49.0;
    const TOP: f32 = 112.0;
    const LEFT: f32 = 122.0;
    // El contorno del teclado, con las flechas adentro.
    let around = Node {
        width: u(18.45 * UNIT + 23.0),
        height: u(6.0 * UNIT + 32.0),
        border: UiRect::all(u(3.0)),
        border_radius: BorderRadius::all(u(16.0)),
        ..at(LEFT - 14.0, TOP - 14.0)
    };
    sheet.spawn((around, BorderColor::all(GRAY)));
    for (i, caps) in ROWS.iter().enumerate() {
        let mut x = LEFT;
        // La fila de las funciones va un poco separada.
        let y = TOP + i as f32 * UNIT + if i > 0 { 9.0 } else { 0.0 };
        for &Cap(width, name, code, topic) in *caps {
            let size = width.abs() * UNIT;
            if width > 0.0 {
                let node = Node {
                    width: u(size - 5.0),
                    height: u(UNIT - 5.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(u(if topic.is_some() { 2.2 } else { 1.4 })),
                    border_radius: BorderRadius::all(u(7.0)),
                    ..at(x, y)
                };
                let color = topic.map_or(GRAY.with_alpha(0.55), Topic::color);
                let mut cap = sheet.spawn((node, BorderColor::all(color)));
                if topic.is_some() {
                    let text = legend(name, lang);
                    let size = if text.chars().count() > 2 { 14.0 } else { 20.0 };
                    let lamp = Lamp { trigger: Trigger::Key(code), style: Glow::Fill, color, glow: 0.0 };
                    cap.insert((lamp, BackgroundColor(Color::NONE)));
                    cap.with_child((words(text, size, color), Lamp { style: Glow::Ink, ..lamp }));
                }
            }
            x += size;
        }
    }

    const SCALE: f32 = 0.74;
    let corner = Vec2::new(1108.0, TOP + 4.0);
    drawing(sheet, assets, "mouse", Vec2::new(260.0, 400.0), corner, SCALE);
    let parts = parts();
    for (name, trigger, topic) in [
        ("mouse_left", Trigger::Click(MouseButton::Left), Topic::Fire),
        ("mouse_right", Trigger::Click(MouseButton::Right), Topic::Sight),
        ("mouse_wheel", Trigger::Wheel, Topic::Sight),
        ("mouse_move", Trigger::Motion, Topic::View),
    ] {
        piece(sheet, assets, (name, parts[name]), corner, SCALE, trigger, topic.color());
    }

    // Tres columnas, con dos o tres temas en cada una.
    let columns: [&[usize]; 3] = [&[0, 5], &[1, 3], &[2, 4, 6]];
    for (i, topics) in columns.into_iter().enumerate() {
        let node = Node { flex_direction: FlexDirection::Column, row_gap: u(18.0), ..at(LEFT + 418.0 * i as f32, 462.0) };
        sheet.spawn(node).with_children(|column| {
            for (topic, notes) in topics.iter().map(|&topic| NOTES[topic]) {
                column.spawn(Node { flex_direction: FlexDirection::Column, row_gap: u(5.0), ..default() }).with_children(
                    |group| {
                        group.spawn(words(lang.of(topic.name()), 17.0, topic.color()));
                        for &(keys, does) in notes {
                            group.spawn(words(lang.of(keys), 19.0, topic.color())).with_child((
                                TextSpan::new(format!("   {}", lang.of(does))),
                                font(18.0),
                                TextColor(CREAM.with_alpha(0.9)),
                            ));
                        }
                    },
                );
            }
        });
    }
}

/// Enciende lo que se está tocando.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn light_lamps(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    gamepads: Query<&Gamepad>,
    mut lamps: Query<(&mut Lamp, Option<&mut ImageNode>, Option<&mut BackgroundColor>, Option<&mut TextColor>)>,
) {
    let pressed = |button| gamepads.iter().any(|gamepad| gamepad.pressed(button));
    let dt = time.delta_secs();
    for (mut lamp, image, back, text) in &mut lamps {
        let on = match lamp.trigger {
            Trigger::Key(key) => keys.pressed(key),
            Trigger::Click(button) => buttons.pressed(button),
            Trigger::Wheel => scroll.delta != Vec2::ZERO,
            Trigger::Motion => motion.delta.length_squared() > 1.0,
            Trigger::Pad(button) => pressed(button),
            Trigger::LeftStick => gamepads.iter().any(|gamepad| gamepad.left_stick().length() > 0.2),
            Trigger::RightStick => {
                pressed(GamepadButton::RightThumb) || gamepads.iter().any(|gamepad| gamepad.right_stick().length() > 0.2)
            }
            Trigger::Cross => [GamepadButton::DPadUp, GamepadButton::DPadDown, GamepadButton::DPadLeft, GamepadButton::DPadRight]
                .into_iter()
                .any(pressed),
        };
        // Se enciende de golpe y se apaga de a poco.
        lamp.glow = if on { 1.0 } else { lamp.glow * (-dt * 7.0).exp() };
        let color = match lamp.style {
            Glow::Fill => lamp.color.with_alpha(lamp.glow),
            Glow::Ink => lamp.color.mix(&DARK, lamp.glow),
        };
        if let Some(mut text) = text {
            text.0 = color;
        } else if let Some(mut image) = image {
            image.color = color;
        } else if let Some(mut back) = back {
            back.0 = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada pieza que nombra la ayuda está en los dibujos, y las filas del teclado miden todas lo mismo.
    #[test]
    fn the_drawings_have_every_part() {
        let parts = parts();
        for callout in &CALLOUTS {
            assert!(parts.contains_key(callout.part), "{}", callout.part);
        }
        for (i, caps) in ROWS.iter().enumerate() {
            // Sin contar las flechas, que van al costado.
            let mut width = 0.0;
            let edge = caps.iter().take_while(|cap| i < 4 || cap.0 > 0.0).map(|cap| cap.0.abs()).inspect(|w| width += w).count();
            assert!(edge > 5 && (width - 15.0f32).abs() < 1e-4, "fila {i}: {width}");
        }
    }

    /// Cada tecla iluminada figura en las explicaciones.
    #[test]
    fn every_lit_key_is_explained() {
        for cap in ROWS.iter().flat_map(|caps| caps.iter()) {
            let Some(topic) = cap.3 else { continue };
            let arrow = "↑←↓→".contains(cap.1);
            let notes = NOTES.iter().find(|(other, _)| *other == topic).unwrap().1;
            for lang in Lang::ALL {
                let name = legend(cap.1, lang);
                assert!(arrow || notes.iter().any(|&(keys, _)| lang.of(keys).contains(name)), "{name}");
            }
        }
    }
}
