//! Escena: cielo, sol, cámara y ubicación de los tanques.

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    camera::Exposure,
    core_pipeline::tonemapping::Tonemapping,
    light::{
        Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap,
        SunDisk, atmosphere::ScatteringMedium, light_consts::lux,
    },
    pbr::{AtmosphereSettings, ScreenSpaceAmbientOcclusion},
    post_process::bloom::Bloom,
    prelude::*,
};

use crate::{
    ai::Patrol,
    camera::{Follow, Orbit, REST_DISTANCE, REST_PITCH, Shake, yaw_behind},
    controls::Player,
    mission::Objective,
    scatter::Clearings,
    sight::Sight,
    tank::{self, TankModel, TankSpecs},
    terrain::{SUMMIT, Terrain},
    trails::Trail,
    weapons::{Projectile, effects::Particles},
};

/// (modelo, x, z, orientación del casco y de la torreta en grados)
pub const TANKS: [(TankModel, f32, f32, f32, f32); 7] = [
    (TankModel::PanzerII, 0.0, 0.0, 14.0, -22.0),
    (TankModel::Sherman, 26.0, -62.0, 150.0, 18.0),
    (TankModel::Sherman, -34.0, -95.0, 70.0, 48.0),
    (TankModel::Sherman, 78.0, -170.0, -110.0, -35.0),
    (TankModel::Sherman, -70.0, -230.0, 165.0, 0.0),
    // Provisorio: muestra cómo queda un Sherman destruido.
    (TankModel::ShermanWreck, 58.0, -40.0, 215.0, 0.0),
    // En la cima del djebel, a 850 m del punto de partida: un blanco para el tiro lejano (pedido de Emi).
    (TankModel::Sherman, SUMMIT.x, SUMMIT.y, 70.0, 35.0),
];

/// Los que hay que dejar fuera de combate para ganar. El de la montaña es un extra.
const OBJECTIVES: std::ops::RangeInclusive<usize> = 1..=4;
/// Los que se mueven, y el radio de la zona que recorren, en metros.
pub const PATROLS: [(usize, f32); 2] = [(2, 48.0), (3, 70.0)];

/// Vuelve a empezar la partida.
#[derive(Message)]
pub struct Restart;

/// Cuando se cambian los tanques de una partida por los de la siguiente.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Restarting;

/// Los tanques de la escena, en el orden de `TANKS`: el primero es el del jugador.
#[derive(Resource, Default)]
pub struct Cast(pub Vec<Entity>);

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cast>()
            .insert_resource(GlobalAmbientLight::NONE)
            .insert_resource(DirectionalLightShadowMap { size: 4096 })
            .add_systems(Startup, (spawn_sky_and_camera, spawn_tanks))
            .add_systems(Update, (clear_field, spawn_tanks).chain().in_set(Restarting).run_if(on_message::<Restart>));
    }
}

/// Vista con la que empieza la partida: detrás del jugador.
fn first_view() -> Orbit {
    Orbit { yaw: yaw_behind(Quat::from_rotation_y(TANKS[0].3.to_radians())), pitch: REST_PITCH, distance: REST_DISTANCE }
}

/// Saca los tanques y lo que quedó de la partida anterior, y devuelve la cámara a su lugar.
#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn clear_field(
    mut commands: Commands,
    mut cast: ResMut<Cast>,
    shots: Query<Entity, With<Projectile>>,
    trails: Query<Entity, With<Trail>>,
    mut particles: ResMut<Particles>,
    mut sight: ResMut<Sight>,
    mut shake: ResMut<Shake>,
    camera: Single<(&mut Orbit, &mut Follow, &mut Projection)>,
) {
    for entity in cast.0.drain(..).chain(&shots).chain(&trails) {
        commands.entity(entity).despawn();
    }
    *particles = Particles::default();
    *shake = Shake::default();
    let (mut orbit, mut follow, mut projection) = camera.into_inner();
    (*orbit, *follow) = (first_view(), Follow::default());
    sight.leave(&mut projection);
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
        sun_shadows(false),
        Transform::from_xyz(-0.75, 0.62, 0.50).looking_at(Vec3::ZERO, Vec3::Y),
        SunDisk::EARTH,
    ));

    commands.spawn((
        Camera3d::default(),
        first_view(),
        Follow::default(),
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

/// Hasta dónde llegan las sombras. Por la mira se ve un campo angosto y lejano: se reparten sobre más distancia.
pub fn sun_shadows(through_sight: bool) -> CascadeShadowConfig {
    let (first_cascade_far_bound, maximum_distance) = if through_sight { (90.0, 1300.0) } else { (11.0, 420.0) };
    CascadeShadowConfigBuilder { num_cascades: 4, first_cascade_far_bound, maximum_distance, ..default() }.build()
}

fn spawn_tanks(
    mut commands: Commands,
    assets: Res<AssetServer>,
    terrain: Res<Terrain>,
    mut clearings: ResMut<Clearings>,
    specs: Res<TankSpecs>,
    mut cast: ResMut<Cast>,
) {
    for (index, (model, x, z, yaw, turret)) in TANKS.into_iter().enumerate() {
        let mut place = terrain.resting_transform(x, z, yaw.to_radians(), model.footprint());
        place.translation.y -= model.sinkage();
        let tank = tank::spawn(&mut commands, &assets, &specs, model, place, turret.to_radians());
        if index == 0 {
            commands.entity(tank).insert(Player);
        }
        if OBJECTIVES.contains(&index) {
            commands.entity(tank).insert(Objective);
        }
        if let Some((_, radius)) = PATROLS.iter().find(|patrol| patrol.0 == index) {
            commands.entity(tank).insert(Patrol::new(Vec2::new(x, z), *radius));
        }
        clearings.0.push((Vec2::new(x, z), 5.5));
        cast.0.push(tank);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El Sherman de la montaña se ve entero desde el arranque y se recorta contra el cielo.
    #[test]
    fn the_far_sherman_stands_out_on_its_summit() {
        let terrain = Terrain::generate();
        let (_, x, z, ..) = TANKS[6];
        let distance = x.hypot(z);
        assert!((840.0..860.0).contains(&distance), "{distance} m");
        let eye = terrain.height(0.0, 0.0) + 1.9;
        let slope = |height: f32, reach: f32| (height - eye) / reach;
        let ground = |reach: f32| slope(terrain.height(x / distance * reach, z / distance * reach), reach);
        let foot = slope(terrain.height(x, z) + 0.4, distance);
        assert!((1..205).all(|step| ground(step as f32 * 4.0) < foot), "algo lo tapa");
        assert!(
            (1..200).all(|step| ground(distance + 10.0 + step as f32 * 25.0) < foot + slope(eye + 0.5, distance)),
            "tiene una montaña detrás"
        );
        assert!(terrain.normal(x, z, 3.0).y > 0.98, "la cima no es pareja");
    }
}
