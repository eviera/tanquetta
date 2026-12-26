//! Escena de la fase 0: cielo, sol, suelo y siluetas de los tanques a escala real.

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    camera::Exposure,
    core_pipeline::tonemapping::Tonemapping,
    light::{
        Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder, SunDisk,
        atmosphere::ScatteringMedium, light_consts::lux,
    },
    pbr::{AtmosphereSettings, ScreenSpaceAmbientOcclusion},
    post_process::bloom::Bloom,
    prelude::*,
};

use crate::terrain;

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GlobalAmbientLight::NONE)
            .add_systems(Startup, (spawn_sky_and_camera, spawn_ground, spawn_tanks));
    }
}

fn spawn_sky_and_camera(mut commands: Commands, mut mediums: ResMut<Assets<ScatteringMedium>>) {
    commands.spawn(Atmosphere::earth(
        mediums.add(ScatteringMedium::earth(256, 256)),
    ));

    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            // La atmósfera se encarga de atenuar la luz solar sin filtrar.
            illuminance: lux::RAW_SUNLIGHT,
            ..default()
        },
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 15.0,
            maximum_distance: 500.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(-0.7, 0.55, 0.45).looking_at(Vec3::ZERO, Vec3::Y),
        SunDisk::EARTH,
    ));

    let focus = Vec3::new(0.0, terrain::height(0.0, 0.0) + 1.6, 0.0);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(focus + Vec3::new(5.0, 2.2, 9.5))
            .looking_at(focus + Vec3::new(1.0, 0.0, -6.0), Vec3::Y),
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight::default(),
        Exposure { ev100: 13.5 },
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
        Msaa::Off,
        TemporalAntiAliasing::default(),
        ScreenSpaceAmbientOcclusion::default(),
    ));
}

fn spawn_ground(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Suelo"),
        Mesh3d(meshes.add(terrain::build_mesh())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.76, 0.62, 0.43),
            perceptual_roughness: 0.95,
            reflectance: 0.2,
            ..default()
        })),
    ));
}

/// Medidas reales en metros. La silueta se reemplaza por el modelo definitivo en la fase 7.
struct Silhouette {
    name: &'static str,
    color: Color,
    length: f32,
    width: f32,
    height: f32,
    track_width: f32,
    barrel_length: f32,
    barrel_radius: f32,
}

const PANZER_II: Silhouette = Silhouette {
    name: "Panzer II Ausf. F",
    color: Color::srgb(0.55, 0.45, 0.28),
    length: 4.81,
    width: 2.28,
    height: 2.15,
    track_width: 0.30,
    barrel_length: 1.1,
    barrel_radius: 0.025,
};

const SHERMAN: Silhouette = Silhouette {
    name: "Sherman M4A1",
    color: Color::srgb(0.27, 0.29, 0.16),
    length: 5.84,
    width: 2.62,
    height: 2.74,
    track_width: 0.42,
    barrel_length: 2.2,
    barrel_radius: 0.06,
};

fn spawn_tanks(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut spawn = |tank: &Silhouette, x: f32, z: f32, yaw: f32| {
        let mut paint = |color: Color| {
            materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.8,
                ..default()
            })
        };
        let body = paint(tank.color);
        let tracks = paint(Color::srgb(0.08, 0.075, 0.07));
        let (l, w, h) = (tank.length, tank.width, tank.height);

        // El frente mira hacia −Z.
        let parts = [
            (
                Cuboid::new(w - 2.0 * tank.track_width, h * 0.36, l * 0.94),
                Vec3::Y * h * 0.36,
                &body,
            ),
            (
                Cuboid::new(w * 0.94, h * 0.18, l * 0.62),
                Vec3::Y * h * 0.60,
                &body,
            ),
            (
                Cuboid::new(tank.track_width, h * 0.42, l),
                Vec3::new((w - tank.track_width) / 2.0, h * 0.21, 0.0),
                &tracks,
            ),
            (
                Cuboid::new(tank.track_width, h * 0.42, l),
                Vec3::new((tank.track_width - w) / 2.0, h * 0.21, 0.0),
                &tracks,
            ),
        ];
        commands
            .spawn((
                Name::new(tank.name),
                terrain::resting_transform(x, z, yaw),
                Visibility::default(),
            ))
            .with_children(|parent| {
                for (shape, position, material) in parts {
                    parent.spawn((
                        Mesh3d(meshes.add(shape)),
                        MeshMaterial3d(material.clone()),
                        Transform::from_translation(position),
                    ));
                }
                parent.spawn((
                    Mesh3d(meshes.add(Cylinder::new(w * 0.33, h * 0.31))),
                    MeshMaterial3d(body.clone()),
                    Transform::from_xyz(0.0, h * 0.845, -l * 0.04),
                ));
                parent.spawn((
                    Mesh3d(meshes.add(Cylinder::new(tank.barrel_radius, tank.barrel_length))),
                    MeshMaterial3d(body.clone()),
                    Transform::from_xyz(
                        0.0,
                        h * 0.85,
                        -l * 0.04 - w * 0.33 - tank.barrel_length / 2.0,
                    )
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                ));
            });
    };

    spawn(&PANZER_II, 0.0, 0.0, 0.25);
    spawn(&SHERMAN, 14.0, -32.0, 2.6);
    spawn(&SHERMAN, -12.0, -55.0, 1.2);
    spawn(&SHERMAN, 45.0, -110.0, -1.9);
    spawn(&SHERMAN, -40.0, -160.0, 2.9);
}
