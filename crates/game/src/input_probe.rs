//! Panel de diagnóstico: muestra en vivo lo que se lee del control y del teclado.
//! Existe para verificar el control de Xbox One en macOS y en Windows (riesgo de la fase 0).

use std::fmt::Write;

use bevy::prelude::*;

pub struct InputProbePlugin;

#[derive(Component)]
struct ProbeText;

impl Plugin for InputProbePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_panel)
            .add_systems(Update, update_panel);
    }
}

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        ProbeText,
        Text::default(),
        TextFont::from_font_size(15.0),
        TextColor(Color::WHITE),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            padding: UiRect::all(px(10)),
            ..default()
        },
    ));
}

fn update_panel(
    gamepads: Query<(&Gamepad, Option<&Name>)>,
    keys: Res<ButtonInput<KeyCode>>,
    mut text: Single<&mut Text, With<ProbeText>>,
) {
    let mut out = String::from("PRUEBA DE CONTROLES\n");
    if gamepads.is_empty() {
        out.push_str("Control: no detectado\n");
    }
    for (gamepad, name) in &gamepads {
        let axis = |axis| gamepad.get(axis).unwrap_or(0.0);
        let trigger = |button| gamepad.get(button).unwrap_or(0.0);
        let pressed: Vec<_> = gamepad.get_pressed().map(|b| format!("{b:?}")).collect();
        // Escribir en un String no puede fallar.
        let _ = writeln!(
            out,
            "Control: {}\nStick izq.  {:+.2} {:+.2}\nStick der.  {:+.2} {:+.2}\nLT {:.2}   RT {:.2}\nBotones: {}",
            name.map_or("sin nombre", |n| n.as_str()),
            axis(GamepadAxis::LeftStickX),
            axis(GamepadAxis::LeftStickY),
            axis(GamepadAxis::RightStickX),
            axis(GamepadAxis::RightStickY),
            trigger(GamepadButton::LeftTrigger2),
            trigger(GamepadButton::RightTrigger2),
            if pressed.is_empty() {
                "-".into()
            } else {
                pressed.join(", ")
            },
        );
    }
    let held: Vec<_> = keys.get_pressed().map(|k| format!("{k:?}")).collect();
    let _ = write!(
        out,
        "Teclas: {}",
        if held.is_empty() {
            "-".into()
        } else {
            held.join(", ")
        }
    );
    text.0 = out;
}
