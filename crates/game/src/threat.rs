//! Lo que el jugador sabe de los tiros que recibe: cómo está su tanque, qué le hizo el último y de dónde vino.

use bevy::{math::Rot2, prelude::*};

use crate::{
    camera::{CameraSet, Orbit, Shake},
    controls::Player,
    damage::{Damage, TankHit},
    menu::Menu,
    weapons::Impact,
    world::Restarting,
};

/// Barra de estado, en puntos.
const GAUGE: Vec2 = Vec2::new(190.0, 7.0);
/// Segundos que se lee lo que hizo un tiro, y los que se ve de dónde vino.
const READ: f32 = 6.0;
const POINTING: f32 = 3.5;
/// Lo que tardan en irse.
const FADE: f32 = 0.8;
/// Marcas de dirección a la vez, y a qué distancia del centro van.
const MARKS: usize = 4;
const RING: f32 = 175.0;
const MARK: Vec2 = Vec2::new(64.0, 5.0);
/// Color según si el blindaje aguantó.
const HELD: Color = Color::srgb(1.0, 0.85, 0.55);
const PIERCED: Color = Color::srgb(1.0, 0.24, 0.15);

pub struct ThreatPlugin;

impl Plugin for ThreatPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(Update, ((notice, point).chain().after(CameraSet), gauge).after(Restarting));
    }
}

#[derive(Component)]
struct Gauge;
#[derive(Component)]
struct Fill;
/// Qué hizo el último tiro, y hace cuánto.
#[derive(Component)]
struct Report(f32);
/// Marca que señala de dónde vino un tiro.
#[derive(Component)]
struct Pointer {
    /// Hacia el que tiró, en el mundo.
    toward: Vec3,
    age: f32,
    color: Color,
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            Gauge,
            Node {
                position_type: PositionType::Absolute,
                left: px(12),
                bottom: px(52),
                flex_direction: FlexDirection::Column,
                row_gap: px(5),
                ..default()
            },
        ))
        .with_children(|gauge| {
            gauge.spawn((
                Report(READ),
                Text::default(),
                TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(13.5)),
                TextColor(Color::NONE),
                TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK },
            ));
            gauge
                .spawn((
                    Node { width: px(GAUGE.x), height: px(GAUGE.y), ..default() },
                    BackgroundColor(Color::srgba(0.05, 0.05, 0.05, 0.6)),
                    Outline::new(px(1.5), px(0), Color::srgba(0.0, 0.0, 0.0, 0.7)),
                ))
                .with_child((Fill, Node { height: percent(100), ..default() }, BackgroundColor::DEFAULT));
        });
    for _ in 0..MARKS {
        commands.spawn((
            Pointer { toward: Vec3::ZERO, age: POINTING, color: Color::NONE },
            Node {
                position_type: PositionType::Absolute,
                width: px(MARK.x),
                height: px(MARK.y),
                left: percent(50),
                top: percent(50),
                margin: UiRect { left: px(-MARK.x / 2.0), top: px(-MARK.y / 2.0), ..default() },
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(Color::NONE),
            UiTransform::default(),
        ));
    }
}

/// Se entera de los tiros que pegaron en el tanque.
fn notice(
    mut impacts: MessageReader<Impact>,
    mut hits: MessageReader<TankHit>,
    mut shake: ResMut<Shake>,
    player: Query<Entity, With<Player>>,
    mut report: Single<(&mut Report, &mut Text)>,
    mut pointers: Query<&mut Pointer>,
) {
    let Ok(player) = player.single() else { return };
    for impact in impacts.read().filter(|impact| impact.target == Some(player) && impact.shooter != player) {
        let through = impact.report.as_ref().is_some_and(|report| report.verdict == armor::Verdict::Penetrated);
        // El golpe se siente según la energía: poco un 2 cm, mucho un 120 mm.
        shake.0 = shake.0.max((0.05 * (impact.energy / 30_000.0).powf(0.35)).min(0.35));
        let toward = -impact.velocity;
        // Los de una ráfaga comparten la marca; si no hay ninguna para ese lado, se usa la más vieja.
        let same = |pointer: &Pointer| pointer.age < POINTING && pointer.toward.angle_between(toward) < 0.3;
        let rank = |pointer: &Pointer| if same(pointer) { f32::INFINITY } else { pointer.age };
        if let Some(mut pointer) = pointers.iter_mut().max_by(|a, b| rank(a).total_cmp(&rank(b))) {
            // Si alguno perforó, queda en rojo.
            let color = if through {
                PIERCED
            } else if same(&pointer) {
                pointer.color
            } else {
                HELD
            };
            *pointer = Pointer { toward, age: 0.0, color };
        }
    }
    for hit in hits.read().filter(|hit| hit.tank == player) {
        let (since, text) = &mut *report;
        since.0 = 0.0;
        text.0.clone_from(&hit.text);
    }
}

fn point(
    time: Res<Time>,
    camera: Single<&Transform, With<Orbit>>,
    mut pointers: Query<(&mut Pointer, &mut UiTransform, &mut BackgroundColor)>,
) {
    for (mut pointer, mut place, mut background) in &mut pointers {
        pointer.age = (pointer.age + time.delta_secs()).min(POINTING);
        let alpha = ((POINTING - pointer.age) / FADE).min(1.0) * 0.85;
        background.0 = pointer.color.with_alpha(alpha * pointer.color.alpha());
        if alpha > 0.0 {
            let angle = turn(**camera, pointer.toward);
            let (sin, cos) = angle.sin_cos();
            *place = UiTransform { translation: Val2::px(sin * RING, -cos * RING), rotation: Rot2::radians(angle), ..default() };
        }
    }
}

/// Ángulo, en el sentido de las agujas del reloj, entre el frente de la cámara y una dirección.
fn turn(camera: Transform, toward: Vec3) -> f32 {
    let ahead = camera.forward().xz().normalize_or(Vec2::NEG_Y);
    ahead.angle_to(toward.xz())
}

fn gauge(
    time: Res<Time>,
    menu: Option<Res<Menu>>,
    player: Query<&Damage, With<Player>>,
    mut frame: Single<&mut Visibility, With<Gauge>>,
    mut fill: Single<(&mut Node, &mut BackgroundColor), With<Fill>>,
    mut report: Single<(&mut Report, &mut TextColor, &mut TextShadow)>,
) {
    let Ok(damage) = player.single() else { return };
    let shown = if menu.is_some_and(|menu| menu.open()) { Visibility::Hidden } else { Visibility::Inherited };
    frame.set_if_neq(shown);
    let level = damage.condition.integrity.clamp(0.0, 100.0) as f32;
    fill.0.width = percent(level);
    // Los mismos colores que la barra de los enemigos.
    fill.1.0 = Color::hsva(level * 1.2, 0.85, 0.88, 0.95);
    report.0.0 += time.delta_secs();
    let alpha = ((READ - report.0.0) / FADE).clamp(0.0, 1.0);
    report.1.0 = Color::srgba(1.0, 1.0, 1.0, alpha);
    report.2.color = Color::srgba(0.0, 0.0, 0.0, alpha);
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use super::*;

    /// La marca sale arriba si el tiro vino de adelante, a la derecha si vino de la derecha y abajo si vino de atrás.
    #[test]
    fn the_mark_points_at_the_shooter() {
        let camera = Transform::from_xyz(0.0, 3.0, 0.0).looking_to(Vec3::X, Vec3::Y);
        assert!(turn(camera, Vec3::new(5.0, 1.0, 0.0)).abs() < 1e-3);
        assert!((turn(camera, Vec3::Z) - FRAC_PI_2).abs() < 1e-3);
        assert!((turn(camera, Vec3::NEG_Z) + FRAC_PI_2).abs() < 1e-3);
        assert!((turn(camera, Vec3::NEG_X).abs() - PI).abs() < 1e-3);
    }
}
