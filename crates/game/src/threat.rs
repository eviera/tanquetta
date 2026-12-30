//! Lo que el jugador sabe de los tiros que recibe: cómo está su tanque, qué se rompió y cuánto falta para arreglarlo, qué le hizo el
//! último y de dónde vino.

use bevy::{math::Rot2, prelude::*};

use crate::{
    camera::{CameraSet, Orbit, Shake},
    controls::{Player, Switch},
    damage::{Damage, Dying, TankHit, crash::Crash, faults::Repairs},
    instruments::{MINIMAP_TOP, Panel},
    lang::Lang,
    menu::Menu,
    weapons::Impact,
    world::Restarting,
};

/// Barra de estado, en puntos.
const GAUGE: Vec2 = Vec2::new(190.0, 7.0);
/// Averías que se muestran a la vez, y colores: lo que se está arreglando y lo que espera a que el tanque se detenga.
const ROWS: usize = 6;
const MENDING: Color = Color::srgb(1.0, 0.62, 0.2);
const HELD_UP: Color = Color::srgb(1.0, 0.24, 0.15);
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
        app.add_systems(Startup, spawn)
            .add_systems(Update, ((notice, point).chain().after(CameraSet), gauge, list_faults, place_faults).after(Restarting));
    }
}

#[derive(Component)]
struct Gauge;
#[derive(Component)]
struct Fill;
/// La lista de averías.
#[derive(Component)]
struct Faults;
/// Renglón de una avería, contando desde arriba. Adentro van el texto y lo que ya se arregló.
#[derive(Component)]
struct Row(usize);
#[derive(Component)]
struct Trouble(usize);
#[derive(Component)]
struct Mended(usize);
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
    commands
        .spawn((
            Faults,
            Node {
                position_type: PositionType::Absolute,
                left: px(12),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Start,
                row_gap: px(3),
                ..default()
            },
        ))
        .with_children(|list| {
            for row in 0..ROWS {
                list.spawn((
                    Row(row),
                    Node {
                        display: Display::None,
                        min_width: px(GAUGE.x),
                        padding: UiRect::axes(px(7), px(4)),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(2),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
                ))
                .with_children(|line| {
                    line.spawn((
                        Trouble(row),
                        Text::default(),
                        TextLayout::no_wrap(),
                        TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(13.5)),
                        TextColor(MENDING),
                        TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK },
                    ));
                    line.spawn((
                        Node { width: percent(100), height: px(3), ..default() },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.16)),
                    ))
                    .with_child((
                        Mended(row),
                        Node { height: percent(100), ..default() },
                        BackgroundColor(MENDING),
                    ));
                });
            }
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
    mut crashes: MessageReader<Crash>,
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
    for crash in crashes.read().filter(|crash| crash.tank == player) {
        shake.0 = shake.0.max(0.05 * crash.severity.sqrt()).min(0.4);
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

/// La lista va arriba del minimapa y, si no está, en su lugar.
fn place_faults(
    menu: Option<Res<Menu>>,
    panels: Query<(&Panel, &Visibility), Without<Faults>>,
    mut list: Single<(&mut Node, &mut Visibility), With<Faults>>,
) {
    let mapped = panels.iter().any(|(panel, visibility)| panel.0 == Switch::Map && *visibility != Visibility::Hidden);
    let bottom = px(if mapped { MINIMAP_TOP + 10.0 } else { 90.0 });
    if list.0.bottom != bottom {
        list.0.bottom = bottom;
    }
    let hidden = menu.is_some_and(|menu| menu.open());
    list.1.set_if_neq(if hidden { Visibility::Hidden } else { Visibility::Inherited });
}

/// Qué está roto y cuánto falta.
fn list_faults(
    lang: Res<Lang>,
    player: Query<(&Damage, &Repairs, Has<Dying>), With<Player>>,
    mut rows: Query<(&Row, &mut Node), Without<Mended>>,
    mut texts: Query<(&Trouble, &mut Text, &mut TextColor)>,
    mut fills: Query<(&Mended, &mut Node, &mut BackgroundColor), Without<Row>>,
) {
    let Ok((damage, repairs, dying)) = player.single() else { return };
    let jobs = if dying { &[][..] } else { &repairs.jobs[..] };
    for (row, mut node) in &mut rows {
        let display = if row.0 < jobs.len() { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    let color = |held: bool| if held { HELD_UP } else { MENDING };
    for (row, mut text, mut tint) in &mut texts {
        let Some(job) = jobs.get(row.0) else { continue };
        let wait = if job.held {
            lang.of(("stop to fix it", "frená para arreglarla")).into()
        } else {
            let relief = if job.fault.wound() { ("relief in ", "reemplazo en ") } else { ("", "") };
            format!("{}{} s", lang.of(relief), job.seconds())
        };
        text.set_if_neq(Text(format!("{}: {wait}", job.label(&damage.armor, *lang))));
        tint.set_if_neq(TextColor(color(job.held)));
    }
    for (row, mut node, mut tint) in &mut fills {
        let Some(job) = jobs.get(row.0) else { continue };
        node.width = percent(100.0 * job.progress());
        tint.set_if_neq(BackgroundColor(color(job.held)));
    }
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
