//! Controles del jugador: teclado, mouse y control de Xbox. Toda la asignación de botones está en este archivo.

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

use crate::vehicle::{Driver, Tank};

/// El tanque que maneja el jugador.
#[derive(Component)]
pub struct Player;

/// Pedidos a la cámara en este cuadro.
#[derive(Resource, Default)]
pub struct CameraInput {
    /// Giro (positivo a la izquierda) y elevación (positivo hacia abajo), en radianes.
    pub look: Vec2,
    /// Factor de acercamiento, en logaritmo.
    pub zoom: f32,
    pub recenter: bool,
}

/// Pide enderezar el tanque si quedó volcado.
#[derive(Message)]
pub struct ResetTank;

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraInput>()
            .add_message::<ResetTank>()
            .add_systems(PreUpdate, (drive, look, grab_cursor).after(bevy::input::InputSystems));
    }
}

const MOUSE_SENSITIVITY: f32 = 0.0025;
/// Radianes por segundo con el stick a fondo y con las teclas.
const STICK_SPEED: f32 = 2.6;
const KEY_SPEED: f32 = 1.6;

fn axis(keys: &ButtonInput<KeyCode>, plus: KeyCode, minus: KeyCode) -> f32 {
    keys.pressed(plus) as i8 as f32 - keys.pressed(minus) as i8 as f32
}

/// Zona muerta radial y respuesta más fina cerca del centro.
fn shape_stick(stick: Vec2) -> Vec2 {
    let length = stick.length();
    if length < 0.12 { Vec2::ZERO } else { stick / length * ((length - 0.12) / 0.88).min(1.0).powf(1.5) }
}

pub fn drive(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut smooth_steer: Local<f32>,
    mut reset: MessageWriter<ResetTank>,
    mut player: Query<&mut Driver, (With<Player>, With<Tank>)>,
) {
    let mut throttle = axis(&keys, KeyCode::ArrowUp, KeyCode::ArrowDown);
    let key_steer = axis(&keys, KeyCode::ArrowRight, KeyCode::ArrowLeft);
    let mut brake = keys.pressed(KeyCode::ShiftLeft) as u8 as f32;
    let mut stick_steer = 0.0;
    let mut wants_reset = keys.just_pressed(KeyCode::Backspace);
    for gamepad in &gamepads {
        let stick = shape_stick(gamepad.left_stick());
        throttle += stick.y;
        stick_steer += stick.x;
        brake = brake.max(gamepad.pressed(GamepadButton::East) as u8 as f32);
        wants_reset |= gamepad.just_pressed(GamepadButton::Select);
    }
    // Con teclas, el conductor mueve la palanca en un cuarto de segundo en vez de golpe.
    let step = time.delta_secs() * 4.0;
    *smooth_steer += (key_steer - *smooth_steer).clamp(-step, step);
    for mut driver in &mut player {
        *driver = Driver {
            throttle: throttle.clamp(-1.0, 1.0),
            steer: (*smooth_steer + stick_steer).clamp(-1.0, 1.0),
            brake: brake.clamp(0.0, 1.0),
        };
    }
    if wants_reset {
        reset.write(ResetTank);
    }
}

fn look(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    gamepads: Query<&Gamepad>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    mut camera: ResMut<CameraInput>,
) {
    let dt = time.delta_secs();
    *camera = CameraInput::default();
    camera.look +=
        Vec2::new(axis(&keys, KeyCode::KeyA, KeyCode::KeyD), axis(&keys, KeyCode::KeyS, KeyCode::KeyW)) * KEY_SPEED * dt;
    if cursor.iter().any(|cursor| cursor.grab_mode != CursorGrabMode::None) {
        camera.look += Vec2::new(-motion.delta.x, motion.delta.y) * MOUSE_SENSITIVITY;
    }
    camera.zoom -= scroll.delta.y * if scroll.unit == MouseScrollUnit::Line { 0.10 } else { 0.004 };
    camera.recenter = keys.just_pressed(KeyCode::KeyC);
    for gamepad in &gamepads {
        let stick = shape_stick(gamepad.right_stick());
        camera.look += Vec2::new(-stick.x, -stick.y) * STICK_SPEED * dt;
        camera.recenter |= gamepad.just_pressed(GamepadButton::RightThumb);
        let pad = |button| gamepad.pressed(button) as i8 as f32;
        camera.zoom += (pad(GamepadButton::DPadDown) - pad(GamepadButton::DPadUp)) * 1.2 * dt;
    }
}

/// El mouse queda capturado al hacer clic en la ventana y se libera con Esc.
fn grab_cursor(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    for mut cursor in &mut cursor {
        if buttons.just_pressed(MouseButton::Left) && cursor.grab_mode == CursorGrabMode::None {
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        }
        if keys.just_pressed(KeyCode::Escape) {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bevy::input::{InputPlugin, gamepad::GamepadAxis};

    use super::*;
    use crate::vehicle::spec::TankSpec;

    fn setup() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin, ControlsPlugin));
        let tank = app.world_mut().spawn((Player, Tank(Arc::new(TankSpec::panzer_ii())), Driver::default())).id();
        app.update();
        (app, tank)
    }

    #[test]
    fn arrows_and_shift_drive() {
        let (mut app, tank) = setup();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ArrowUp);
        keys.press(KeyCode::ArrowLeft);
        keys.press(KeyCode::ShiftLeft);
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.update();
        let driver = app.world().get::<Driver>(tank).unwrap();
        assert_eq!((driver.throttle, driver.brake), (1.0, 1.0));
        assert!(driver.steer < 0.0);
    }

    #[test]
    fn left_stick_and_b_drive() {
        let (mut app, tank) = setup();
        let mut gamepad = Gamepad::default();
        gamepad.analog_mut().set(GamepadAxis::LeftStickY, -1.0);
        gamepad.analog_mut().set(GamepadAxis::LeftStickX, 0.0);
        gamepad.digital_mut().press(GamepadButton::East);
        app.world_mut().spawn(gamepad);
        app.update();
        let driver = app.world().get::<Driver>(tank).unwrap();
        assert_eq!((driver.throttle, driver.brake), (-1.0, 1.0));
    }
}
