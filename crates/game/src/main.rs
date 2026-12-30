//! Tanquetta: punto de entrada del juego.

mod ai;
mod audio;
mod binoculars;
mod camera;
mod capture;
mod commander;
mod controls;
mod damage;
mod dust;
mod graphics;
mod hud;
mod instruments;
mod lang;
mod menu;
mod mission;
mod particles;
mod physics;
mod scatter;
mod sight;
mod sky;
mod tank;
mod terrain;
mod threat;
mod town;
mod trails;
mod vehicle;
mod weapons;
mod world;

use std::time::Duration;

use avian3d::prelude::*;
use bevy::{
    image::{ImageAddressMode, ImageFilterMode, ImageSamplerDescriptor},
    prelude::*,
    time::common_conditions::on_timer,
    window::{PresentMode, WindowResolution},
};
use common::{Lang, Message};
use map::Map;

/// Mapa pedido al abrir el juego: `--map nombre`, o el nombre solo. Sin nada, `maps/sidi-bou-zid.ron`.
fn chosen_map() -> Result<Map, Message> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flagged = args
        .iter()
        .position(|arg| arg == "--map")
        .map(|i| args.get(i + 1).ok_or_else(|| ("the map name is missing".into(), "falta el nombre del mapa".into())));
    let bare = args.first().filter(|arg| !arg.starts_with('-'));
    match flagged.transpose()?.or(bare) {
        Some(name) => Map::find(name),
        None => Map::usual(),
    }
}

fn main() {
    let mut map = chosen_map().unwrap_or_else(|error| {
        let lang = Lang::saved();
        eprintln!("{}: {}", lang.of(("That map cannot be played", "No se puede jugar ese mapa")), lang.read(&error));
        std::process::exit(1);
    });
    let title = world::window_title(&map);
    let capture = capture::CapturePlugin::from_args();
    if let Some(sky) = capture.as_ref().and_then(|capture| capture.sky) {
        map.sky = sky;
        map.settle();
    }
    if let Some(model) = capture.as_ref().and_then(|capture| capture.player) {
        map.player.change_model(model);
    }
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title,
                    resolution: WindowResolution::new(1600, 900),
                    // Sin sincronización vertical, las capturas miden el rendimiento real.
                    present_mode: if capture.is_some() { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync },
                    ..default()
                }),
                ..default()
            })
            .set(ImagePlugin {
                // Repetición y filtrado anisotrópico para que el suelo no se empaste a lo lejos.
                default_sampler: ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    mag_filter: ImageFilterMode::Linear,
                    min_filter: ImageFilterMode::Linear,
                    mipmap_filter: ImageFilterMode::Linear,
                    anisotropy_clamp: 8,
                    ..default()
                },
            }),
    )
    .insert_resource(terrain::Terrain::new(&map.land))
    .insert_resource(world::Scenario(map))
    .add_plugins((
        physics::PhysicsCorePlugin,
        PhysicsDebugPlugin,
        terrain::TerrainPlugin,
        physics::GroundPlugin,
        scatter::ScatterPlugin,
        vehicle::VehiclePlugin,
        weapons::WeaponsPlugin,
        (particles::ParticlesPlugin, weapons::effects::EffectsPlugin, dust::DustPlugin),
        (damage::DamagePlugin, damage::fate::FatePlugin, damage::marks::MarksPlugin),
        vehicle::visuals::VehicleVisualsPlugin,
        (tank::TankPlugin, trails::TrailsPlugin, town::TownPlugin),
        (world::WorldPlugin, sky::SkyPlugin, ai::AiPlugin, mission::MissionPlugin, audio::AudioPlugin),
        controls::ControlsPlugin,
        camera::CameraPlugin,
    ))
    .insert_gizmo_config(
        // Solo formas y contactos: la suspensión lanza decenas de rayos por paso y dibujarlos tapa todo.
        PhysicsGizmos {
            aabb_color: None,
            raycast_color: None,
            raycast_point_color: None,
            raycast_normal_color: None,
            shapecast_color: None,
            shapecast_shape_color: None,
            shapecast_point_color: None,
            shapecast_normal_color: None,
            ..default()
        },
        GizmoConfig { enabled: capture.as_ref().is_some_and(|capture| capture.colliders), ..default() },
    )
    .add_systems(
        Update,
        (toggle_colliders.run_if(menu::playing), limit_colliders.run_if(on_timer(Duration::from_millis(500))), reset_tank),
    );
    if capture.as_ref().is_none_or(|capture| capture.shows_game()) {
        app.add_plugins((
            hud::HudPlugin,
            threat::ThreatPlugin,
            instruments::InstrumentsPlugin { remember: capture.is_none() },
            mission::MissionHudPlugin,
            (sight::SightHudPlugin, binoculars::BinocularsHudPlugin),
            damage::bar::BarPlugin,
            damage::hitcam::HitcamPlugin,
            damage::chart::ChartPlugin,
        ));
    }
    app.add_plugins(lang::LangPlugin {
        forced: capture.as_ref().and_then(|capture| capture.lang.clone()),
        remember: capture.is_none(),
    });
    app.add_plugins(commander::CommanderPlugin {
        remember: capture.is_none(),
        subtitles: capture.as_ref().is_none_or(|capture| capture.shows_game()),
    });
    app.add_plugins(graphics::GraphicsPlugin {
        forced: capture.as_ref().and_then(|capture| capture.graphics.clone()),
        remember: capture.is_none(),
    });
    // Las capturas van directo al mapa, salvo que se pida el menú.
    if capture.as_ref().is_none_or(|capture| capture.menu) {
        let direct = std::env::args().any(|arg| arg == "--skip-menu");
        app.add_plugins(menu::MenuPlugin { on_title: !direct, scripted: capture.is_some() });
    }
    if let Some(capture) = capture {
        app.add_plugins(capture);
    } else {
        // Cada partida tiene su propia suerte.
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos() as u64);
        app.insert_resource(weapons::Dice(now));
    }
    app.run();
}

/// F3 muestra las formas de choque.
fn toggle_colliders(keys: Res<ButtonInput<KeyCode>>, mut gizmos: ResMut<GizmoConfigStore>) {
    if keys.just_pressed(KeyCode::F3) {
        let config = gizmos.config_mut::<PhysicsGizmos>().0;
        config.enabled ^= true;
    }
}

/// Dibuja solo las rocas cercanas al jugador: hay miles y todas juntas frenan el juego.
fn limit_colliders(
    mut commands: Commands,
    gizmos: Res<GizmoConfigStore>,
    player: Single<&Transform, With<controls::Player>>,
    rocks: Query<(Entity, &Transform, Has<DebugRender>), With<scatter::Rock>>,
) {
    if !gizmos.config::<PhysicsGizmos>().0.enabled {
        return;
    }
    for (rock, transform, hidden) in &rocks {
        let far = transform.translation.distance_squared(player.translation) > 60.0 * 60.0;
        if far && !hidden {
            commands.entity(rock).insert(DebugRender::none());
        } else if !far && hidden {
            commands.entity(rock).remove::<DebugRender>();
        }
    }
}

/// Vuelve a apoyar el tanque del jugador donde está, derecho y quieto.
fn reset_tank(
    mut requests: MessageReader<controls::ResetTank>,
    terrain: Res<terrain::Terrain>,
    mut player: Query<(&mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity), With<controls::Player>>,
) {
    if requests.read().count() == 0 {
        return;
    }
    for (mut position, mut rotation, mut linear, mut angular) in &mut player {
        let yaw = camera::yaw_behind(rotation.0);
        let place = terrain.resting_transform(position.x, position.z, yaw, 1.4);
        position.0 = place.translation + Vec3::Y * 0.3;
        rotation.0 = place.rotation;
        linear.0 = Vec3::ZERO;
        angular.0 = Vec3::ZERO;
    }
}
