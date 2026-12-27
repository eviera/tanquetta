//! Escena: cielo, sol, cámara y ubicación de los tanques.

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    camera::Exposure,
    core_pipeline::tonemapping::Tonemapping,
    light::{
        Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfig, CascadeShadowConfigBuilder, SunDisk,
        atmosphere::ScatteringMedium, light_consts::lux,
    },
    pbr::AtmosphereSettings,
    post_process::bloom::Bloom,
    prelude::*,
};

use map::{Map, Model, Motion, Who};

use crate::{
    ai::Patrol,
    camera::{Follow, Orbit, REST_DISTANCE, REST_PITCH, Shake, yaw_behind},
    controls::Player,
    damage::Damage,
    mission::Objective,
    particles::Particles,
    sight::Sight,
    tank::{self, TankModel, TankSpecs},
    terrain::Terrain,
    trails::Trail,
    weapons::{Armament, Projectile},
};

/// El mapa que se juega.
#[derive(Resource)]
pub struct Scenario(pub Map);

/// Vuelve a empezar la partida.
#[derive(Message)]
pub struct Restart;

/// Cuando se cambian los tanques de una partida por los de la siguiente.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Restarting;

/// Los tanques de la escena, en el orden del mapa: el primero es el del jugador.
#[derive(Resource, Default)]
pub struct Cast(pub Vec<Entity>);

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cast>()
            .insert_resource(GlobalAmbientLight::NONE)
            .add_systems(Startup, (spawn_sky_and_camera, spawn_tanks))
            .add_systems(Update, (clear_field, spawn_tanks).chain().in_set(Restarting).run_if(on_message::<Restart>));
    }
}

/// Vista con la que empieza la partida: detrás del jugador.
fn first_view(map: &Map) -> Orbit {
    Orbit { yaw: yaw_behind(Quat::from_rotation_y(-map.player.heading.to_radians())), pitch: REST_PITCH, distance: REST_DISTANCE }
}

/// Saca los tanques y lo que quedó de la partida anterior, y devuelve la cámara a su lugar.
#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn clear_field(
    mut commands: Commands,
    scenario: Res<Scenario>,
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
    particles.clear();
    *shake = Shake::default();
    let (mut orbit, mut follow, mut projection) = camera.into_inner();
    (*orbit, *follow) = (first_view(&scenario.0), Follow::default());
    sight.leave(&mut projection);
}

fn spawn_sky_and_camera(mut commands: Commands, scenario: Res<Scenario>, mut mediums: ResMut<Assets<ScatteringMedium>>) {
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
        first_view(&scenario.0),
        Follow::default(),
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight::default(),
        Exposure { ev100: 13.4 },
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
        Msaa::Off,
        TemporalAntiAliasing::default(),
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
    scenario: Res<Scenario>,
    specs: Res<TankSpecs>,
    mut cast: ResMut<Cast>,
) {
    for (who, unit) in scenario.0.units() {
        let model = match unit.model {
            Model::PanzerII => TankModel::PanzerII,
            Model::Sherman if unit.wrecked() => TankModel::ShermanWreck,
            Model::Sherman => TankModel::Sherman,
        };
        // En Bevy los giros crecen hacia el oeste.
        let (yaw, turret) = (-unit.heading.to_radians(), -unit.turret.to_radians());
        let mut place = terrain.resting_transform(unit.at.0, unit.at.1, yaw, model.footprint());
        place.translation.y -= model.sinkage();
        let tank = tank::spawn(&mut commands, &assets, &specs, model, place, turret);
        let mut tank = commands.entity(tank);
        cast.0.push(tank.id());
        if model == TankModel::ShermanWreck {
            continue;
        }
        tank.insert(Damage::of(unit));
        if unit.model == Model::PanzerII {
            tank.insert(Armament::of(unit));
        }
        if who == Who::Player {
            tank.insert(Player);
        } else if unit.counts() {
            tank.insert(Objective);
        }
        if let (Who::Enemy(_), Motion::Patrol(radius)) = (who, unit.motion) {
            tank.insert(Patrol::new(unit.position(), radius));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El Sherman de la montaña se ve entero desde el arranque y se recorta contra el cielo.
    #[test]
    fn the_far_sherman_stands_out_on_its_summit() {
        let terrain = Terrain::default();
        let (x, z) = Map::demo().enemies[5].at;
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
