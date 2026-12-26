//! Visor orbital provisorio para mirar los tanques de cerca. En la fase 2 lo reemplaza la cámara de juego.

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
};

use crate::terrain::Terrain;

/// Puntos que se pueden mirar, en orden.
#[derive(Resource, Default)]
pub struct Focus {
    pub targets: Vec<(Vec3, &'static str)>,
    pub current: usize,
}

/// Posición de la cámara alrededor del objetivo: ángulos en radianes, distancia en metros.
#[derive(Component, Clone, Copy)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

#[derive(Component)]
struct HelpText;

pub struct ViewerPlugin {
    pub show_help: bool,
}

impl Plugin for ViewerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Focus>().add_systems(Update, (control, follow).chain());
        if self.show_help {
            app.add_systems(Startup, spawn_help).add_systems(Update, update_help);
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn control(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    gamepads: Query<&Gamepad>,
    mut focus: ResMut<Focus>,
    mut orbit: Single<&mut Orbit>,
) {
    let step = time.delta_secs();
    let axis = |plus, minus| keys.pressed(plus) as i8 as f32 - keys.pressed(minus) as i8 as f32;
    let mut turn =
        Vec2::new(axis(KeyCode::ArrowRight, KeyCode::ArrowLeft), axis(KeyCode::ArrowUp, KeyCode::ArrowDown)) * 1.4 * step;
    let mut zoom = axis(KeyCode::KeyX, KeyCode::KeyZ) * 1.2 * step;
    let mut change = keys.just_pressed(KeyCode::Tab) as i32;
    if buttons.pressed(MouseButton::Left) {
        turn += Vec2::new(-motion.delta.x, motion.delta.y) * 0.005;
    }
    zoom -= scroll.delta.y * if scroll.unit == MouseScrollUnit::Line { 0.10 } else { 0.004 };
    for gamepad in &gamepads {
        let stick = gamepad.right_stick();
        turn += Vec2::new(-stick.x, stick.y) * 2.0 * step;
        let trigger = |button| gamepad.get(button).unwrap_or(0.0);
        zoom += (trigger(GamepadButton::LeftTrigger2) - trigger(GamepadButton::RightTrigger2)) * 1.5 * step;
        change += gamepad.just_pressed(GamepadButton::South) as i32;
    }
    orbit.yaw += turn.x;
    orbit.pitch = (orbit.pitch + turn.y).clamp(-0.05, 1.45);
    orbit.distance = (orbit.distance * zoom.exp()).clamp(2.5, 120.0);
    if change > 0 && !focus.targets.is_empty() {
        focus.current = (focus.current + 1) % focus.targets.len();
    }
}

fn follow(focus: Res<Focus>, terrain: Res<Terrain>, camera: Single<(&Orbit, &mut Transform)>) {
    let Some((target, _)) = focus.targets.get(focus.current) else { return };
    let (orbit, mut transform) = camera.into_inner();
    let direction = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0) * Vec3::Z;
    let mut eye = *target + direction * orbit.distance;
    eye.y = eye.y.max(terrain.height(eye.x, eye.z) + 0.35);
    *transform = Transform::from_translation(eye).looking_at(*target, Vec3::Y);
}

fn spawn_help(mut commands: Commands) {
    commands.spawn((
        HelpText,
        Text::default(),
        TextFont::from_font_size(14.0),
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.4)),
        Node { position_type: PositionType::Absolute, bottom: px(12), left: px(12), padding: UiRect::all(px(8)), ..default() },
    ));
}

fn update_help(focus: Res<Focus>, mut text: Single<&mut Text, With<HelpText>>) {
    if focus.is_changed() {
        let name = focus.targets.get(focus.current).map_or("", |(_, name)| name);
        text.0 = format!(
            "{name}\nGirar: flechas, arrastrar el mouse o stick derecho\nZoom: Z / X, rueda o gatillos\nSiguiente tanque: Tab o botón A"
        );
    }
}
