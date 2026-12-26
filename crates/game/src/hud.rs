//! Indicadores en pantalla: velocidad, marcha, puntería y ayuda de controles.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    controls::Player,
    vehicle::{Tank, Turret, VehicleState},
};

#[derive(Component)]
struct Dashboard;
#[derive(Component)]
struct Help;
/// Marca de hacia dónde apunta de verdad el cañón.
#[derive(Component)]
struct GunMarker;

const HELP: &str = "CONTROLES (H para ocultar)
Avanzar, retroceder, girar: flechas / stick izquierdo
Frenar: Shift izquierdo / B
Cámara y torreta: mouse (clic para capturarlo, Esc lo libera) o W A S D / stick derecho
Alejar y acercar: rueda / cruceta
Cámara atrás del tanque: C / apretar stick derecho
Enderezar si volcaste: Retroceso / botón Vista
Ver las formas de choque: F3";

const MARKER_SIZE: f32 = 16.0;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud).add_systems(Update, (update_dashboard, toggle_help, place_gun_marker));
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
    commands.spawn((Help, Text::new(HELP), panel(Node { top: px(12), left: px(12), ..default() })));
    // Punto central: a dónde se quiere apuntar.
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_child((
            Node { width: px(5), height: px(5), border_radius: BorderRadius::MAX, ..default() },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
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

fn place_gun_marker(
    spatial: SpatialQuery,
    player: Query<(Entity, &Tank, &Turret, &Transform), With<Player>>,
    colliders: Query<&ColliderOf>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut marker: Single<(&mut Node, &mut Visibility), With<GunMarker>>,
) {
    let (node, visibility) = &mut *marker;
    **visibility = Visibility::Hidden;
    let Ok((tank, Tank(spec), turret, transform)) = player.single() else { return };
    let (x, length, _) = spec.turret.barrel;
    let gun = *transform
        * Transform::from_translation(spec.turret.pivot.into()).with_rotation(Quat::from_rotation_y(turret.yaw))
        * Transform::from_translation(spec.turret.gun_pivot.into()).with_rotation(Quat::from_rotation_x(turret.pitch));
    let muzzle = gun.transform_point(Vec3::new(x, 0.0, -length));
    let own = |collider: Entity| colliders.get(collider).is_ok_and(|body| body.body == tank);
    let hit =
        spatial.cast_ray_predicate(muzzle, gun.forward(), 3000.0, true, &SpatialQueryFilter::default(), &|entity| !own(entity));
    let point = muzzle + gun.forward() * hit.map_or(1500.0, |hit| hit.distance);
    let (camera, view) = *camera;
    if let Ok(position) = camera.world_to_viewport(view, point) {
        node.left = px(position.x - MARKER_SIZE / 2.0);
        node.top = px(position.y - MARKER_SIZE / 2.0);
        **visibility = Visibility::Inherited;
    }
}
