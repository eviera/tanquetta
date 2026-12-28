//! La ayuda: el control y el teclado dibujados, con lo que se usa iluminado y qué hace cada cosa.
//!
//! Los colores agrupan por tema, y son los mismos en las dos pantallas. Al apretar un botón o una tecla, se enciende en el dibujo.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Topic {
    Drive,
    View,
    Fire,
    Ammo,
    Sight,
    Game,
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
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Drive => "MANEJAR",
            Self::View => "CÁMARA Y TORRETA",
            Self::Fire => "DISPARAR",
            Self::Ammo => "MUNICIÓN",
            Self::Sight => "MIRA",
            Self::Game => "PARTIDA",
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

/// Parte del dibujo que se ilumina.
#[derive(Component)]
pub struct Lamp {
    trigger: Trigger,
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
        off(1.0), off(1.0), off(1.0), off(1.0), off(1.0), key(2.0, "Retroceso", KeyCode::Backspace, Topic::Drive),
    ],
    &[
        off(1.5), key(1.0, "Q", KeyCode::KeyQ, Topic::Sight), key(1.0, "W", KeyCode::KeyW, Topic::Drive), off(1.0),
        key(1.0, "R", KeyCode::KeyR, Topic::Ammo), off(1.0), off(1.0), off(1.0), off(1.0), off(1.0), off(1.0), off(1.0), off(1.0),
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
        key(1.0, "C", KeyCode::KeyC, Topic::View), off(1.0), off(1.0), off(1.0), off(1.0), off(1.0), off(1.0), off(1.0), off(2.75),
        gap(1.4), key(1.0, "↑", KeyCode::ArrowUp, Topic::View),
    ],
    &[
        off(1.25), off(1.25), off(1.25), key(6.25, "Espacio", KeyCode::Space, Topic::Fire), off(1.25), off(1.25), off(1.25),
        off(1.25), gap(0.4), key(1.0, "←", KeyCode::ArrowLeft, Topic::View), key(1.0, "↓", KeyCode::ArrowDown, Topic::View),
        key(1.0, "→", KeyCode::ArrowRight, Topic::View),
    ],
];

/// Qué hace cada tecla, por tema.
const NOTES: [(Topic, &[(&str, &str)]); 6] = [
    (
        Topic::Drive,
        &[
            ("W", "avanzar"),
            ("S", "frenar; si se mantiene, retroceder"),
            ("A  D", "girar"),
            ("Retroceso", "enderezar el tanque si volcó"),
        ],
    ),
    (Topic::View, &[("Mouse o flechas", "girar la cámara y apuntar"), ("C", "cámara a su lugar")]),
    (Topic::Fire, &[("Clic izquierdo o Espacio", "disparar lo elegido"), ("F", "MG 34, sin elegirla")]),
    (
        Topic::Ammo,
        &[
            ("1", "Pzgr. 39, perforante"),
            ("2", "Pzgr. 40, de tungsteno"),
            ("3", "Sprgr. 39, explosiva"),
            ("4", "MG 34"),
            ("R", "recargar"),
        ],
    ),
    (Topic::Sight, &[("Clic derecho o Q", "entrar y salir"), ("Rueda, o Z  X", "poner la distancia")]),
    (
        Topic::Game,
        &[("Esc", "pausa"), ("F5", "empezar de nuevo"), ("G", "nivel gráfico"), ("H", "ver los controles en pantalla")],
    ),
];

/// Un cartel del control: la pieza que señala, de qué lado va, a qué altura del dibujo, y qué dice.
struct Callout {
    part: &'static str,
    trigger: Trigger,
    topic: Topic,
    right: bool,
    height: f32,
    title: &'static str,
    detail: &'static str,
}

const fn callout(
    part: &'static str,
    trigger: Trigger,
    topic: Topic,
    right: bool,
    height: f32,
    title: &'static str,
    detail: &'static str,
) -> Callout {
    Callout { part, trigger, topic, right, height, title, detail }
}

/// Hasta esta altura, el cartel va arriba del control y pegado a su línea.
const ABOVE: f32 = 0.0;

#[rustfmt::skip]
const CALLOUTS: [Callout; 10] = [
    callout("pad_lt", Trigger::Pad(GamepadButton::LeftTrigger2), Topic::Sight, false, 80.0, "Mira", "entrar y salir"),
    callout("pad_lb", Trigger::Pad(GamepadButton::LeftTrigger), Topic::Ammo, false, 170.0, "Munición siguiente", ""),
    callout("pad_left_stick", Trigger::LeftStick, Topic::Drive, false, 270.0, "Manejar", "avanzar, retroceder y girar"),
    callout("pad_cross", Trigger::Cross, Topic::Sight, false, 400.0, "↑ ↓  Distancia de la mira", "← →  elegir munición"),
    callout("pad_view", Trigger::Pad(GamepadButton::Select), Topic::Drive, false, -44.0, "Enderezar el tanque", ""),
    callout("pad_menu", Trigger::Pad(GamepadButton::Start), Topic::Game, true, -44.0, "Pausa", "mantener: empezar de nuevo"),
    callout("pad_rt", Trigger::Pad(GamepadButton::RightTrigger2), Topic::Fire, true, 80.0, "Disparar", "lo que esté elegido"),
    callout("pad_rb", Trigger::Pad(GamepadButton::RightTrigger), Topic::Fire, true, 170.0, "Ametralladora MG 34", "sin tener que elegirla"),
    callout("pad_x", Trigger::Pad(GamepadButton::West), Topic::Ammo, true, 352.0, "Recargar", ""),
    callout("pad_right_stick", Trigger::RightStick, Topic::View, true, 432.0, "Cámara y torreta", "apretarlo: cámara a su lugar"),
];

/// Ancho del diseño: lo que entra en la pantalla más angosta.
const WIDTH: f32 = 1440.0;

/// Dónde va cada pieza de los dibujos.
fn parts() -> HashMap<String, (f32, f32, f32, f32)> {
    ron::from_str(include_str!("../../../../assets/textures/menu/parts.ron")).unwrap_or_else(|error| panic!("parts.ron: {error}"))
}

pub fn spawn(stage: &mut ChildSpawnerCommands, assets: &AssetServer, pad: bool) {
    let center = Node { width: percent(100), height: percent(100), justify_content: JustifyContent::Center, ..default() };
    stage.spawn(center).with_children(|center| {
        center.spawn(Node { width: u(WIDTH), height: percent(100), ..default() }).with_children(|sheet| {
            tabs(sheet, pad);
            if pad {
                gamepad(sheet, assets)
            } else {
                keyboard(sheet, assets)
            }
            let hint = if pad {
                "Apretá un botón y se ilumina     Y: ver el teclado     B: volver"
            } else {
                "Apretá una tecla y se ilumina     Tab: ver el control     Esc: volver"
            };
            row(sheet, 846.0).with_child(words(hint, 16.0, CREAM.with_alpha(0.7)));
        });
    });
}

/// Fila centrada a cierta altura.
fn row<'a>(sheet: &'a mut ChildSpawnerCommands, top: f32) -> EntityCommands<'a> {
    let node = Node { width: percent(100), justify_content: JustifyContent::Center, column_gap: u(12.0), ..at(0.0, top) };
    sheet.spawn(node)
}

fn tabs(sheet: &mut ChildSpawnerCommands, pad: bool) {
    let shape = Node { padding: UiRect::axes(u(22.0), u(9.0)), border_radius: BorderRadius::all(u(6.0)), ..default() };
    row(sheet, 34.0).with_children(|row| {
        for (name, own) in [("Control de Xbox", true), ("Teclado y mouse", false)] {
            let (back, ink) =
                if own == pad { (AMBER, Color::srgb(0.10, 0.07, 0.04)) } else { (Color::srgba(1.0, 1.0, 1.0, 0.10), CREAM) };
            row.spawn((Press::Tab(own), shape.clone(), BackgroundColor(back))).with_child(words(name, 19.0, ink));
        }
        let back = (Press::Back, shape.clone(), BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.10)));
        row.spawn(back).with_child(words("Volver", 19.0, CREAM));
    });
}

/// El dibujo apagado de un aparato.
fn drawing(sheet: &mut ChildSpawnerCommands, assets: &AssetServer, name: &str, size: Vec2, corner: Vec2, scale: f32) {
    let node = Node { width: u(size.x * scale), height: u(size.y * scale), ..at(corner.x, corner.y) };
    sheet.spawn((ImageNode::new(assets.load(format!("textures/menu/{name}.png"))), node));
}

/// Una pieza iluminada, encima del dibujo.
fn lamp(
    sheet: &mut ChildSpawnerCommands,
    assets: &AssetServer,
    name: &str,
    (x, y, w, h): (f32, f32, f32, f32),
    corner: Vec2,
    scale: f32,
    lamp: Lamp,
) {
    let node = Node { width: u(w * scale), height: u(h * scale), ..at(corner.x + x * scale, corner.y + y * scale) };
    let image = ImageNode::new(assets.load(format!("textures/menu/{name}.png"))).with_color(lamp.color);
    sheet.spawn((image, node, lamp));
}

fn gamepad(sheet: &mut ChildSpawnerCommands, assets: &AssetServer) {
    const SCALE: f32 = 0.84;
    // Las líneas terminan a esta distancia del centro.
    const REACH: f32 = 446.0;
    let corner = Vec2::new(WIDTH / 2.0 - 500.0 * SCALE, 206.0);
    drawing(sheet, assets, "gamepad", Vec2::new(1000.0, 690.0), corner, SCALE);
    let parts = parts();
    for callout in &CALLOUTS {
        let place = parts[callout.part];
        let color = callout.topic.color();
        lamp(sheet, assets, callout.part, place, corner, SCALE, Lamp { trigger: callout.trigger, color, glow: 0.0 });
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
            if level == from.y || (level - from.y).abs() < h * SCALE / 2.0 { from.x + side * w * SCALE * 0.42 } else { from.x };
        let line = |left: f32, top: f32, width: f32, height: f32| {
            (Node { width: u(width), height: u(height), ..at(left, top) }, BackgroundColor(color.with_alpha(0.85)))
        };
        const THICK: f32 = 2.0;
        sheet.spawn(line(start.min(end), level - THICK / 2.0, (end - start).abs(), THICK));
        if start == from.x {
            let rim = from.y + (level - from.y).signum() * h * SCALE * 0.42;
            sheet.spawn(line(from.x - THICK / 2.0, level.min(rim), THICK, (level - rim).abs()));
        }
        // El cartel, del lado de afuera y con el título a la altura de la línea.
        let mut node = Node { flex_direction: FlexDirection::Column, row_gap: u(3.0), ..at(end + 12.0, level - 13.0) };
        if !callout.right {
            (node.left, node.right, node.align_items) = (auto(), u(WIDTH - end + 12.0), AlignItems::End);
        }
        sheet.spawn(node).with_children(|sign| {
            sign.spawn(words(callout.title, 21.0, color));
            if !callout.detail.is_empty() {
                sign.spawn(words(callout.detail, 17.0, CREAM.with_alpha(0.85)));
            }
        });
    }
}

fn keyboard(sheet: &mut ChildSpawnerCommands, assets: &AssetServer) {
    const UNIT: f32 = 49.0;
    const TOP: f32 = 112.0;
    const LEFT: f32 = 122.0;
    for (i, caps) in ROWS.iter().enumerate() {
        let mut x = LEFT;
        // La fila de las funciones va un poco separada.
        let y = TOP + i as f32 * UNIT + if i > 0 { 9.0 } else { 0.0 };
        for &Cap(width, legend, code, topic) in *caps {
            let size = width.abs() * UNIT;
            if width > 0.0 {
                let node = Node {
                    width: u(size - 5.0),
                    height: u(UNIT - 5.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(u(1.0)),
                    border_radius: BorderRadius::all(u(6.0)),
                    ..at(x, y)
                };
                let edge = BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.13));
                let mut cap = sheet.spawn((node, BackgroundColor(Color::srgba(0.13, 0.13, 0.14, 0.92)), edge));
                if let Some(topic) = topic {
                    let size = if legend.chars().count() > 2 { 14.0 } else { 20.0 };
                    cap.insert((Lamp { trigger: Trigger::Key(code), color: topic.color(), glow: 0.0 }, BoxShadow::default()));
                    cap.with_child(words(legend, size, Color::srgb(0.08, 0.06, 0.05)));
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
        lamp(sheet, assets, name, parts[name], corner, SCALE, Lamp { trigger, color: topic.color(), glow: 0.0 });
    }

    // Tres columnas, con dos temas en cada una.
    let columns = [[0, 5], [1, 3], [2, 4]];
    for (i, topics) in columns.into_iter().enumerate() {
        let node = Node { flex_direction: FlexDirection::Column, row_gap: u(18.0), ..at(LEFT + 418.0 * i as f32, 462.0) };
        sheet.spawn(node).with_children(|column| {
            for (topic, notes) in topics.map(|topic| NOTES[topic]) {
                column.spawn(Node { flex_direction: FlexDirection::Column, row_gap: u(5.0), ..default() }).with_children(
                    |group| {
                        group.spawn(words(topic.name(), 17.0, topic.color()));
                        for (keys, does) in notes {
                            group.spawn(words(*keys, 19.0, topic.color())).with_child((
                                TextSpan::new(format!("   {does}")),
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
    mut lamps: Query<(&mut Lamp, Option<&mut ImageNode>, Option<&mut BackgroundColor>, Option<&mut BoxShadow>, &mut UiTransform)>,
) {
    let pressed = |button| gamepads.iter().any(|gamepad| gamepad.pressed(button));
    let dt = time.delta_secs();
    for (mut lamp, image, back, shadow, mut transform) in &mut lamps {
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
        let color = lamp.color.mix(&Color::srgb(1.0, 0.98, 0.92), 0.75 * lamp.glow);
        if let Some(mut image) = image {
            // Las piezas son grises: se las pasa de 1 para que enciendan de verdad.
            image.color = (color.to_linear() * (1.0 + 0.5 * lamp.glow)).with_alpha(1.0).into();
        } else if let Some(mut back) = back {
            back.0 = color;
        }
        if let Some(mut shadow) = shadow {
            let halo = lamp.color.with_alpha(0.34 + 0.5 * lamp.glow);
            *shadow = BoxShadow::new(halo, u(0.0), u(0.0), u(1.0 + 3.0 * lamp.glow), u(10.0 + 8.0 * lamp.glow));
        }
        transform.scale = Vec2::splat(1.0 + 0.06 * lamp.glow);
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
            assert!(arrow || notes.iter().any(|(keys, _)| keys.contains(cap.1)), "{}", cap.1);
        }
    }
}
