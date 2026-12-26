//! Escena: cielo, sol, cámara y ubicación de los tanques.

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    camera::Exposure,
    core_pipeline::tonemapping::Tonemapping,
    light::{
        Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder, DirectionalLightShadowMap, SunDisk,
        atmosphere::ScatteringMedium, light_consts::lux,
    },
    pbr::{AtmosphereSettings, ScreenSpaceAmbientOcclusion},
    post_process::bloom::Bloom,
    prelude::*,
};

use crate::{
    scatter::Clearings,
    tank::{self, TankModel, TurretYaw},
    terrain::Terrain,
    viewer::{Focus, Orbit},
};

/// (modelo, x, z, orientación del casco y de la torreta en grados, nombre)
const TANKS: [(TankModel, f32, f32, f32, f32, &str); 6] = [
    (TankModel::PanzerII, 0.0, 0.0, 14.0, -22.0, "Panzer II"),
    (TankModel::Sherman, 26.0, -62.0, 150.0, 18.0, "Sherman M4A1"),
    (TankModel::Sherman, -34.0, -95.0, 70.0, 48.0, "Sherman M4A1"),
    (TankModel::Sherman, 78.0, -170.0, -110.0, -35.0, "Sherman M4A1"),
    (TankModel::Sherman, -70.0, -230.0, 165.0, 0.0, "Sherman M4A1"),
    // Provisorio: muestra cómo queda un Sherman destruido.
    (TankModel::ShermanWreck, 58.0, -40.0, 215.0, 0.0, "Sherman destruido"),
];

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GlobalAmbientLight::NONE)
            .insert_resource(DirectionalLightShadowMap { size: 4096 })
            .add_systems(Startup, (spawn_sky_and_camera, spawn_tanks));
    }
}

fn spawn_sky_and_camera(mut commands: Commands, mut mediums: ResMut<Assets<ScatteringMedium>>) {
    commands.spawn(Atmosphere::earth(mediums.add(ScatteringMedium::earth(256, 256))));

    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            contact_shadows_enabled: true,
            // La atmósfera se encarga de atenuar la luz solar sin filtrar.
            illuminance: lux::RAW_SUNLIGHT,
            ..default()
        },
        CascadeShadowConfigBuilder { num_cascades: 4, first_cascade_far_bound: 11.0, maximum_distance: 420.0, ..default() }
            .build(),
        Transform::from_xyz(-0.75, 0.62, 0.50).looking_at(Vec3::ZERO, Vec3::Y),
        SunDisk::EARTH,
    ));

    commands.spawn((
        Camera3d::default(),
        Orbit { yaw: -0.75, pitch: 0.16, distance: 9.0 },
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight::default(),
        Exposure { ev100: 13.4 },
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
        Msaa::Off,
        TemporalAntiAliasing::default(),
        ScreenSpaceAmbientOcclusion::default(),
    ));
}

fn spawn_tanks(
    mut commands: Commands,
    assets: Res<AssetServer>,
    terrain: Res<Terrain>,
    mut clearings: ResMut<Clearings>,
    mut focus: ResMut<Focus>,
) {
    for (model, x, z, yaw, turret, name) in TANKS {
        let tank = tank::spawn(&mut commands, &assets, &terrain, model, x, z, yaw);
        commands.entity(tank).insert(TurretYaw(turret.to_radians()));
        clearings.0.push((Vec2::new(x, z), 5.5));
        focus.targets.push((Vec3::new(x, terrain.height(x, z) + 1.15, z), name));
    }
}
