//! Indicadores en pantalla: velocidad, marcha, puntería y ayuda de controles.

use avian3d::prelude::*;
use ballistics::Shot;
use bevy::prelude::*;

use crate::{
    camera::{aim, aim_direction},
    controls::Player,
    vehicle::{Tank, Turret, VehicleState},
    weapons::{Armament, Weather, gun::Gun, muzzles, projectile::Scene},
};

#[derive(Component)]
struct Dashboard;
#[derive(Component)]
struct Help;
#[derive(Component)]
struct Ammunition;
/// A dónde se quiere apuntar.
#[derive(Component)]
struct Crosshair;
/// Dónde pegaría un tiro ahora.
#[derive(Component)]
struct GunMarker;

const HELP: &str = "CONTROLES (H para ocultar)
Avanzar, retroceder, girar: flechas / stick izquierdo
Frenar: empujar hacia atrás; si seguís, retrocede
Cámara y torreta: mouse (clic para capturarlo, Esc lo libera) o W A S D / stick derecho
Cañón: clic o Espacio / RT     Ametralladora: F / RB
Munición: 1, 2, 3 / LB o cruceta ← →     Recargar: R / X
Punto blanco: a dónde querés apuntar. Círculo: dónde pega el tiro
Cámara a su lugar: C / apretar stick derecho
Enderezar si volcaste: Retroceso / botón Vista
Ver las formas de choque: F3";

const MARKER_SIZE: f32 = 16.0;
const CROSSHAIR_SIZE: f32 = 5.0;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud)
            .add_systems(Update, (update_dashboard, update_ammunition, toggle_help, place_markers.after(aim)));
    }
}

fn spawn_hud(mut commands: Commands) {
    let panel = |node: Node| {
        (
            // La fuente incluida en Bevy no tiene acentos: se usa la del sistema.
            TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(14.0)),
            TextColor(Color::srgba(1.0, 1.0, 1.0, 0.92)),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.42)),
            Node { position_type: PositionType::Absolute, padding: UiRect::all(px(8)), ..node },
        )
    };
    commands.spawn((Dashboard, Text::default(), panel(Node { bottom: px(12), left: px(12), ..default() })));
    commands.spawn((Ammunition, Text::default(), panel(Node { bottom: px(12), right: px(12), ..default() })));
    commands.spawn((Help, Text::new(HELP), panel(Node { top: px(12), left: px(12), ..default() })));
    // Mira: a dónde se quiere apuntar.
    commands.spawn((
        Crosshair,
        Node {
            position_type: PositionType::Absolute,
            width: px(CROSSHAIR_SIZE),
            height: px(CROSSHAIR_SIZE),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
        Visibility::Hidden,
    ));
    commands.spawn((
        GunMarker,
        Node {
            position_type: PositionType::Absolute,
            width: px(MARKER_SIZE),
            height: px(MARKER_SIZE),
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BorderColor::all(Color::srgba(1.0, 0.85, 0.25, 0.95)),
        Visibility::Hidden,
    ));
}

fn update_dashboard(player: Query<(&VehicleState, &Transform), With<Player>>, mut text: Single<&mut Text, With<Dashboard>>) {
    let Ok((state, transform)) = player.single() else { return };
    let gear = match state.drivetrain.gear {
        0 => "N".into(),
        -1 => "R".into(),
        gear => gear.to_string(),
    };
    let slope = (transform.rotation * Vec3::NEG_Z).y.asin().to_degrees();
    text.0 = format!(
        "{:.0} km/h   marcha {gear}   {:.0} rpm   pendiente {slope:+.0}°",
        (state.motion.speed * 3.6).abs(),
        (state.drivetrain.rpm / 50.0).round() * 50.0,
    );
}

fn toggle_help(keys: Res<ButtonInput<KeyCode>>, mut help: Single<&mut Visibility, With<Help>>) {
    if keys.just_pressed(KeyCode::KeyH) {
        help.toggle_visible_hidden();
    }
}

/// Ubica la mira y la marca del cañón. Esta última muestra dónde pegaría el tiro: calcula la trayectoria entera.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn place_markers(
    fixed: Res<Time<Fixed>>,
    mut scene: Scene,
    weather: Res<Weather>,
    player: Query<(Entity, &Tank, &Turret, &Armament, &Transform, &LinearVelocity), With<Player>>,
    camera: Single<(&Camera, &Transform)>,
    mut markers: Query<(&mut Node, &mut Visibility, Has<GunMarker>), Or<(With<GunMarker>, With<Crosshair>)>>,
) {
    let (camera, view) = *camera;
    let lens = GlobalTransform::from(*view);
    let Ok((tank, Tank(spec), turret, armament, transform, velocity)) = player.single() else { return };
    let [(muzzle, axis), _] = muzzles(spec, &turret.between_steps(fixed.overstep_fraction()), *transform);
    let round = &armament.cannon.weapon.rounds[armament.cannon.selected()];
    let reach = turret.target.map_or(1500.0, |target| target.distance(muzzle));
    let shot = Shot::fire(round, muzzle.as_dvec3(), axis.as_dvec3(), velocity.0.as_dvec3());
    let strike = scene.predict(shot, &weather.0, tank, reach);
    for (mut node, mut visibility, gun) in &mut markers {
        let (point, size) =
            if gun { (strike, MARKER_SIZE) } else { (view.translation + aim_direction(view) * 1000.0, CROSSHAIR_SIZE) };
        *visibility = Visibility::Hidden;
        if let Ok(position) = camera.world_to_viewport(&lens, point) {
            node.left = px(position.x - size / 2.0);
            node.top = px(position.y - size / 2.0);
            *visibility = Visibility::Inherited;
        }
    }
}

fn update_ammunition(player: Query<&Armament, With<Player>>, mut text: Single<&mut Text, With<Ammunition>>) {
    let Ok(Armament { cannon, coaxial }) = player.single() else { return };
    let state = |gun: &Gun, stored: u32| match gun.reloading() {
        Some(left) => format!("cargando {left:.1} s  /  {stored}"),
        None if gun.loaded() == 0 => "sin munición".into(),
        None => format!("{}  /  {stored}", gun.loaded()),
    };
    let mut lines = Vec::new();
    for (i, round) in cannon.weapon.rounds.iter().enumerate() {
        let stored = cannon.stored(i);
        lines.push(match (i == cannon.selected(), stored) {
            (true, _) => format!("» {}  {}:  {}", i + 1, round.name, state(cannon, stored)),
            (false, 0) => format!("   {}  {}:  agotada", i + 1, round.name),
            (false, _) => format!("   {}  {}:  {stored}", i + 1, round.name),
        });
    }
    lines.push(format!("   {}:  {}", coaxial.weapon.name, state(coaxial, coaxial.stored(0))));
    let lines = lines.join("\n");
    if text.0 != lines {
        text.0 = lines;
    }
}
