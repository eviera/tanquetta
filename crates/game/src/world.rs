//! Escena: cielo, sol, cámara y ubicación de los tanques.

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    camera::{Exposure, ShadowLodOrigin},
    core_pipeline::tonemapping::Tonemapping,
    ecs::{schedule::ScheduleLabel, system::SystemParam},
    light::{
        Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfig, CascadeShadowConfigBuilder, SunDisk,
        atmosphere::ScatteringMedium, light_consts::lux,
    },
    pbr::AtmosphereSettings,
    post_process::bloom::Bloom,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
    window::PrimaryWindow,
};

use map::{Map, Model, Motion, Who};

use crate::{
    ai::Patrol,
    camera::{Follow, Orbit, REST_DISTANCE, REST_PITCH, Shake, yaw_behind},
    controls::Player,
    damage::Damage,
    mission::Objective,
    particles::Particles,
    scatter::Unsown,
    sight::Sight,
    tank::{self, TankModel, TankSpecs},
    terrain::Terrain,
    trails::Trail,
    weapons::{Armament, Projectile},
};

/// El mapa que se juega.
#[derive(Resource)]
pub struct Scenario(pub Map);

/// Cambia de mapa, con el juego abierto.
#[derive(Message)]
pub struct ChangeMap(pub Map);

/// Lo que hay que armar para cada mapa: suelo, rocas y plantas. Corre al arrancar y con cada cambio.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LayOut;

/// Es parte del mapa: se saca al poner otro.
#[derive(Component)]
pub struct Scenery;

/// El mapa que viene, mientras se calcula su relieve.
#[derive(Resource)]
struct Coming(Task<(Map, Terrain)>);

/// Para saber si todavía se está armando un mapa.
#[derive(SystemParam)]
pub struct Travel<'w> {
    coming: Option<Res<'w, Coming>>,
    unsown: Option<Res<'w, Unsown>>,
}

impl Travel<'_> {
    pub fn under_way(&self) -> bool {
        self.coming.is_some() || self.unsown.is_some()
    }
}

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
            .add_message::<ChangeMap>()
            .add_systems(Startup, (spawn_sky_and_camera, spawn_tanks))
            .add_systems(Update, (set_out, arrive.run_if(resource_exists::<Coming>)).chain().before(Restarting))
            .add_systems(Update, (clear_field, spawn_tanks).chain().in_set(Restarting).run_if(on_message::<Restart>));
    }
}

/// Calcula el relieve del mapa pedido aparte, para que la pantalla de carga no se trabe.
fn set_out(mut commands: Commands, mut asked: MessageReader<ChangeMap>) {
    let Some(ChangeMap(map)) = asked.read().last() else { return };
    let map = map.clone();
    commands.insert_resource(Coming(AsyncComputeTaskPool::get().spawn(async move {
        let terrain = Terrain::new(&map.land);
        (map, terrain)
    })));
}

/// Cuando está listo, cambia un mapa por el otro y empieza la partida.
fn arrive(world: &mut World) {
    let Some((map, terrain)) = check_ready(&mut world.resource_mut::<Coming>().0) else { return };
    world.remove_resource::<Coming>();
    info!("mapa nuevo: {}", map.name);
    if let Ok(mut window) = world.query_filtered::<&mut Window, With<PrimaryWindow>>().single_mut(world) {
        window.title = window_title(&map);
    }
    let old: Vec<Entity> = world.query_filtered::<Entity, With<Scenery>>().iter(world).collect();
    world.insert_resource(terrain);
    world.insert_resource(Scenario(map));
    // Primero lo nuevo: así las texturas del suelo siguen en uso y no se leen otra vez.
    world.run_schedule(LayOut);
    for entity in old {
        world.despawn(entity);
    }
    world.write_message(Restart);
}

pub fn window_title(map: &Map) -> String {
    format!("Tanquetta: {}", map.name)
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
        // Las sombras se eligen por la distancia a esta cámara. Sin esto Bevy toma una cualquiera, que puede ser la del menú, y lo que
        // está a más de 60 m del centro del mapa se queda sin sombra.
        ShadowLodOrigin,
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
    use std::time::Duration;

    use avian3d::prelude::Position;
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::{
        physics::{GroundPlugin, PhysicsCorePlugin, TICK_RATE},
        vehicle::{VehiclePlugin, spawn_body, spec::TankSpec},
    };

    /// Al cambiar de mapa queda un solo suelo, el nuevo, y los tanques se apoyan en él.
    #[test]
    fn a_new_map_replaces_the_ground_under_the_tanks() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsCorePlugin,
            GroundPlugin,
            VehiclePlugin,
        ))
        .insert_resource(Terrain::default())
        .insert_resource(Scenario(Map::demo()))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / TICK_RATE)))
        .add_message::<ChangeMap>()
        .add_message::<Restart>()
        .add_systems(Update, (set_out, arrive.run_if(resource_exists::<Coming>)).chain());
        app.finish();
        app.cleanup();
        app.update();
        let spec = std::sync::Arc::new(TankSpec::panzer_ii());
        let rest = |app: &mut App| {
            let place = app.world().resource::<Terrain>().resting_transform(300.0, 200.0, 0.0, 1.4);
            let tank = spawn_body(&mut app.world_mut().commands(), spec.clone(), place, 0.0);
            app.world_mut().flush();
            (0..240).for_each(|_| app.update());
            let at = app.world().get::<Position>(tank).unwrap().0;
            let ground = app.world().resource::<Terrain>().height(at.x, at.z);
            assert!((at.y - ground).abs() < 0.5, "quedó en {} y el suelo está en {ground}", at.y);
            app.world_mut().despawn(tank);
            ground
        };
        let before = rest(&mut app);

        let mut map = Map::new(77);
        map.name = "Otro".into();
        app.world_mut().write_message(ChangeMap(map));
        for _ in 0..2000 {
            app.update();
            if app.world().resource::<Scenario>().0.name == "Otro" {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.world().resource::<Scenario>().0.name, "Otro");
        assert_eq!(app.world().resource::<Messages<Restart>>().len(), 1);
        assert_eq!(app.world_mut().query_filtered::<(), With<Scenery>>().iter(app.world()).count(), 2, "suelo y montañas");
        let after = rest(&mut app);
        assert!((before - after).abs() > 1.0, "el relieve es el mismo: {before} y {after}");
    }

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
