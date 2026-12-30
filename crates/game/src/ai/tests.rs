//! Tripulaciones enemigas en un campo plano, con el mismo código del juego.

use std::{sync::Arc, time::Duration};

use armor::{Armor, Kind};
use avian3d::prelude::*;
use bevy::{
    ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
    prelude::*,
    time::TimeUpdateStrategy,
};
use map::{Map, Model, Skill, Unit};

use super::{watch::reach, *};
use crate::{
    controls::Player,
    damage::{Damage, DamagePlugin, Dying},
    physics::{PhysicsCorePlugin, TICK_RATE, ground_layers},
    terrain::Terrain,
    vehicle::{Turret, VehiclePlugin, spawn_body, spec::TankSpec},
    weapons::{Armament, Fired, Impact, Trigger, WeaponsPlugin},
};

/// Los niveles que pelean.
const SKILLS: [Skill; 5] = [Skill::Rookie, Skill::Trained, Skill::Regular, Skill::Veteran, Skill::Elite];

#[derive(Resource, Default)]
struct Log {
    fired: Vec<(Entity, f32)>,
    /// Segundos y si le pegó al jugador.
    landed: Vec<(f32, bool)>,
}

pub struct Field {
    pub app: App,
    pub player: Entity,
}

impl Field {
    /// El jugador en el origen, mirando al norte, con un tanque de este modelo.
    fn new(model: Model, seed: u64) -> Self {
        Self::with(model, seed, |_| {})
    }

    /// Lo mismo, con algo más.
    pub fn with(model: Model, seed: u64, add: impl FnOnce(&mut App)) -> Self {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin))
            .add_plugins((PhysicsCorePlugin, VehiclePlugin, WeaponsPlugin, DamagePlugin, AiPlugin))
            .init_resource::<Log>()
            .insert_resource(Dice(seed))
            .add_systems(
                Update,
                |time: Res<Time>,
                 mut fired: MessageReader<Fired>,
                 mut impacts: MessageReader<Impact>,
                 players: Query<(), With<Player>>,
                 mut log: ResMut<Log>| {
                    let now = time.elapsed_secs();
                    log.fired.extend(fired.read().map(|shot| (shot.shooter, now)));
                    let hit = |impact: &Impact| impact.target.is_some_and(|tank| players.contains(tank));
                    log.landed.extend(impacts.read().map(|impact| (now, hit(impact))));
                },
            )
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / TICK_RATE)));
        add(&mut app);
        // Hay muchas pruebas a la vez: cada una en un solo hilo termina antes.
        for label in
            [First.intern(), PreUpdate.intern(), RunFixedMainLoop.intern(), Update.intern(), PostUpdate.intern(), Last.intern()]
        {
            app.edit_schedule(label, |schedule| _ = schedule.set_executor(SingleThreadedExecutor::new()));
        }
        for label in
            [FixedFirst.intern(), FixedPreUpdate.intern(), FixedUpdate.intern(), FixedPostUpdate.intern(), FixedLast.intern()]
        {
            app.edit_schedule(label, |schedule| _ = schedule.set_executor(SingleThreadedExecutor::new()));
        }
        app.finish();
        app.cleanup();
        let mut field = Self { app, player: Entity::PLACEHOLDER };
        field.block(Vec3::new(0.0, -1.0, 0.0), Vec3::new(6000.0, 2.0, 6000.0));
        field.app.update();
        field.player = field.body(model, 0.0, 0.0, 0.0);
        field.app.world_mut().entity_mut(field.player).insert((Player, Armament::usual(model)));
        field
    }

    pub fn block(&mut self, at: Vec3, size: Vec3) {
        let shape = Collider::cuboid(size.x, size.y, size.z);
        self.app.world_mut().spawn((
            RigidBody::Static,
            shape,
            Transform::from_translation(at),
            ground_layers(),
            Friction::new(0.8),
        ));
    }

    pub fn body(&mut self, model: Model, x: f32, z: f32, heading: f32) -> Entity {
        let place = Transform::from_xyz(x, 0.05, z).with_rotation(Quat::from_rotation_y(-heading.to_radians()));
        let tank = spawn_body(&mut self.app.world_mut().commands(), Arc::new(TankSpec::of(model)), place, 0.0);
        self.app.world_mut().flush();
        let armor = match model {
            Model::PanzerII => Armor::panzer_ii(),
            Model::Tiger => Armor::tiger(),
            Model::Sherman => Armor::sherman(),
            Model::Abrams => Armor::m1a2(),
        };
        self.app.world_mut().entity_mut(tank).insert(Damage::new(Arc::new(armor)));
        tank
    }

    /// Un enemigo a `distance` metros al norte, corrido `x`, con ese rumbo.
    pub fn enemy(&mut self, model: Model, skill: Skill, x: f32, distance: f32, heading: f32) -> Entity {
        let tank = self.body(model, x, -distance, heading);
        let unit = Unit { skill, ..Unit::new(model, Vec2::ZERO, 0.0) };
        man(&mut self.app.world_mut().commands().entity(tank), &unit);
        self.app.world_mut().flush();
        tank
    }

    pub fn run(&mut self, seconds: f64) {
        (0..(seconds * TICK_RATE) as usize).for_each(|_| self.app.update());
    }

    /// Espera hasta que se cumpla algo y devuelve los segundos que tardó.
    fn until(&mut self, limit: f32, mut done: impl FnMut(&World) -> bool) -> Option<f32> {
        (0..(limit as f64 * TICK_RATE) as usize).find_map(|step| {
            self.app.update();
            done(self.app.world()).then_some(step as f32 / TICK_RATE as f32)
        })
    }

    fn spotted(&mut self, tank: Entity, limit: f32) -> Option<f32> {
        self.until(limit, |world| world.get::<Lookout>(tank).unwrap().contact.is_some())
    }

    fn log(&self) -> &Log {
        self.app.world().resource::<Log>()
    }

    /// Para probar la puntería, el jugador no se rompe nunca.
    fn immortal(&mut self) {
        let mut armor = Armor::panzer_ii();
        armor.components.clear();
        armor.wear = armor::Wear { ricochet: 0.0, stopped: 0.0, partial: 0.0, penetrated: 0.0, burst: 0.0 };
        self.app.world_mut().entity_mut(self.player).insert(Damage::new(Arc::new(armor)));
    }
}

/// Cuanto mejor la tripulación, antes y de más lejos lo descubre; y a sus espaldas tarda mucho más.
#[test]
fn better_crews_spot_sooner_and_farther() {
    let time = |skill, distance, heading| {
        let mut field = Field::new(Model::PanzerII, 7);
        let tank = field.enemy(Model::Sherman, skill, 0.0, distance, heading);
        field.spotted(tank, 40.0)
    };
    let mut last = f32::INFINITY;
    for skill in SKILLS {
        let [near, far, behind] = [(100.0, 180.0), (700.0, 180.0), (100.0, 0.0)].map(|(d, h)| time(skill, d, h));
        println!("{skill:?}: a 100 m {near:?} s, a 700 m {far:?} s, de espaldas a 100 m {behind:?} s");
        let near = near.expect("no lo vio a 100 m");
        assert!(near < last, "{skill:?} tarda más que el nivel anterior");
        assert_eq!(far.is_some(), skill >= Skill::Regular, "{skill:?} a 700 m: {far:?}");
        assert!(behind.unwrap_or(99.0) > 1.4 * near);
        last = near;
    }
    // Moverse y disparar se nota desde más lejos; ser más grande, también.
    let (crew, panzer) = (Skill::Regular.crew().unwrap(), Model::PanzerII);
    let still = reach(crew, panzer, 0.0, 0.0, 1.0);
    assert!(reach(crew, panzer, 6.0, 0.0, 1.0) > 1.4 * still && reach(crew, panzer, 0.0, 1.0, 1.0) > 1.9 * still);
    assert!(reach(crew, Model::Abrams, 0.0, 0.0, 1.0) > 1.3 * still && reach(crew, panzer, 0.0, 0.0, 0.15) < 0.2 * still);
}

/// Detrás de un muro no hay nada que ver. Al perderlo de vista no tira, y al rato se olvida.
#[test]
fn what_is_behind_a_wall_is_not_seen() {
    let mut field = Field::new(Model::PanzerII, 7);
    let tank = field.enemy(Model::Sherman, Skill::Trained, 0.0, 150.0, 180.0);
    field.block(Vec3::new(0.0, 5.0, -60.0), Vec3::new(40.0, 10.0, 2.0));
    assert_eq!(field.spotted(tank, 15.0), None);
    // Ya sabe dónde está, pero no lo ve.
    let contact = watch::Contact { at: Vec3::Y, velocity: Vec3::ZERO, since: 10.0, unseen: 5.0 };
    field.app.world_mut().get_mut::<Lookout>(tank).unwrap().contact = Some(contact);
    field.run(8.0);
    assert!(field.log().fired.is_empty(), "le tiró a un muro");
    field.run(8.0);
    assert!(field.app.world().get::<Lookout>(tank).unwrap().contact.is_none(), "no se olvidó");
}

/// El que lo ve les avisa a los que tienen radio.
#[test]
fn good_crews_share_what_they_see() {
    let mut field = Field::new(Model::PanzerII, 7);
    field.immortal();
    // Los dos de espaldas detrás de un muro; el tercero lo ve.
    field.block(Vec3::new(0.0, 5.0, -100.0), Vec3::new(160.0, 10.0, 2.0));
    let [regular, rookie] =
        [(Skill::Regular, -20.0), (Skill::Rookie, 20.0)].map(|(skill, x)| field.enemy(Model::Sherman, skill, x, 200.0, 0.0));
    field.enemy(Model::Sherman, Skill::Elite, -250.0, 60.0, 90.0);
    field.run(6.0);
    let cue = |tank| field.app.world().get::<Lookout>(tank).unwrap().cue().is_some();
    assert!(cue(regular) && !cue(rookie));
}

/// Tiros de una tripulación contra un blanco: segundos hasta el primero y hasta el primer acierto, y parte que acierta.
fn drill(skill: Skill, distance: f32, speed: f32) -> (f32, f32, f32) {
    let runs: Vec<_> = (0..4)
        .map(|seed| {
            let mut field = Field::new(Model::PanzerII, 100 + seed);
            field.immortal();
            let tank = field.enemy(Model::Sherman, skill, 0.0, distance, 180.0);
            let at = Vec3::new(0.0, 1.0, 0.0);
            let contact = watch::Contact { at, velocity: Vec3::ZERO, since: 0.0, unseen: 0.0 };
            field.app.world_mut().get_mut::<Lookout>(tank).unwrap().contact = Some(contact);
            if speed > 0.0 {
                // Se cruza a velocidad pareja, de un lado al otro.
                let mut player = field.app.world_mut().entity_mut(field.player);
                player.insert(RigidBody::Kinematic);
                player.get_mut::<Position>().unwrap().0.x = -speed * 20.0;
                player.get_mut::<LinearVelocity>().unwrap().0.x = speed;
            }
            field.run(40.0);
            let log = field.log();
            let first = log.fired.first().map_or(40.0, |&(_, at)| at);
            let hit = log.landed.iter().find(|(_, hit)| *hit).map_or(40.0, |&(at, _)| at);
            let hits = log.landed.iter().filter(|(_, hit)| *hit).count() as f32;
            (first, hit, hits.min(log.fired.len() as f32) / log.fired.len().max(1) as f32)
        })
        .collect();
    let mean = |of: fn(&(f32, f32, f32)) -> f32| runs.iter().map(of).sum::<f32>() / runs.len() as f32;
    (mean(|run| run.0), mean(|run| run.1), mean(|run| run.2))
}

/// Cuanto mejor la tripulación, antes tira, antes acierta y más acierta.
#[test]
fn better_crews_shoot_sooner_and_hit_more_up_close() {
    compare(150.0, 0.0);
}

#[test]
fn better_crews_shoot_sooner_and_hit_more_from_afar() {
    compare(600.0, 0.0);
}

#[test]
fn better_crews_shoot_sooner_and_hit_more_on_the_move() {
    compare(600.0, 7.0);
}

fn compare(distance: f32, speed: f32) {
    let results = std::thread::scope(|scope| {
        let drills = SKILLS.map(|skill| scope.spawn(move || drill(skill, distance, speed)));
        drills.map(|drill| drill.join().unwrap())
    });
    for (skill, (first, hit, share)) in SKILLS.iter().zip(&results) {
        println!(
            "{distance} m a {speed} m/s, {skill:?}: tira a los {first:.1} s, acierta a los {hit:.1} s, {:.0} %",
            share * 100.0
        );
    }
    assert!(results.windows(2).all(|pair| pair[1].0 < pair[0].0), "un nivel mejor tarda más en tirar");
    assert!(results[4].1 < 0.6 * results[0].1 && results[4].2 >= results[0].2, "la élite no se nota");
    assert!(results[4].2 > 0.6, "la élite yerra mucho");
}

/// La inofensiva no tira ni aunque la tenga adelante y le peguen, y no gira la torreta para mirar.
#[test]
fn a_harmless_crew_never_fires() {
    let mut field = Field::new(Model::PanzerII, 5);
    field.immortal();
    let tank = field.enemy(Model::Abrams, Skill::NoThreat, 0.0, 60.0, 180.0);
    field.app.world_mut().get_mut::<Trigger>(field.player).unwrap().main = true;
    field.app.world_mut().get_mut::<Turret>(field.player).unwrap().target = Some(Vec3::new(0.0, 1.2, -60.0));
    field.run(20.0);
    let world = field.app.world();
    let log = world.resource::<Log>();
    assert!(log.fired.iter().any(|(shooter, _)| *shooter == field.player), "la prueba tiene que tirarle");
    assert!(log.fired.iter().all(|(shooter, _)| *shooter == field.player));
    let turret = world.get::<Turret>(tank).unwrap();
    assert!(turret.target.is_none() && turret.yaw.abs() < 0.01);
}

/// Sin artillero o sin cañón no tira, y no le tira a un compañero que está en el medio.
#[test]
fn it_holds_fire_when_it_cannot_or_should_not_shoot() {
    for broken in [Kind::Gun, Kind::Crew] {
        let mut field = Field::new(Model::PanzerII, 7);
        let tank = field.enemy(Model::Sherman, Skill::Elite, 0.0, 150.0, 180.0);
        let mut damage = field.app.world_mut().get_mut::<Damage>(tank).unwrap();
        let armor = damage.armor.clone();
        let hurt = |part: &armor::Component| part.kind == broken && (broken != Kind::Crew || part.name == "artillero");
        let index = armor.components.iter().position(hurt).unwrap();
        damage.condition.health[index] = 0.0;
        field.run(15.0);
        assert!(field.log().fired.is_empty(), "tiró sin {broken:?}");
    }
    let mut field = Field::new(Model::Abrams, 7);
    field.enemy(Model::Sherman, Skill::Elite, 0.0, 300.0, 180.0);
    // Un compañero sin tripulación, justo delante: tapa el cañón, pero por arriba se alcanza a ver la torreta del Abrams.
    let friend = field.body(Model::Sherman, 0.0, -285.0, 90.0);
    field.run(15.0);
    let health = field.app.world().get::<Damage>(friend).unwrap().condition.integrity;
    assert_eq!(health, 100.0, "le tiró a un compañero");
}

/// De punta a punta: un Sherman destruye al jugador y después no tira más.
#[test]
fn a_crew_can_destroy_the_player_and_then_stops() {
    let mut field = Field::new(Model::PanzerII, 7);
    field.enemy(Model::Sherman, Skill::Regular, 0.0, 200.0, 180.0);
    let player = field.player;
    let fallen = field.until(60.0, |world| world.get::<Dying>(player).is_some()).expect("sobrevivió un minuto entero");
    let shots = field.log().fired.len();
    println!("destruido a los {fallen:.1} s con {shots} tiros");
    assert!((4.0..45.0).contains(&fallen));
    field.run(15.0);
    assert_eq!(field.log().fired.len(), shots, "siguió tirando");
}

/// Los móviles frenan para tirar, los buenos salen a buscarlo, y ninguno se va de su zona.
#[test]
fn patrols_stop_to_fight_and_hunt_within_their_zone() {
    let mut field = Field::new(Model::PanzerII, 7);
    field.immortal();
    field.app.insert_resource(Terrain::default());
    let home = Vec2::new(0.0, -200.0);
    let tank = field.enemy(Model::Sherman, Skill::Veteran, 0.0, 200.0, 180.0);
    field.app.world_mut().entity_mut(tank).insert(Patrol::new(home, 60.0));
    assert!(field.until(40.0, |world| !world.resource::<Log>().fired.is_empty()).is_some(), "no tiró nunca");
    // Aparece un muro que tapa todo: lo pierde de vista.
    let before = field.app.world().get::<Position>(tank).unwrap().0;
    field.block(Vec3::new(0.0, 5.0, -20.0), Vec3::new(600.0, 10.0, 2.0));
    field.run(25.0);
    let after = field.app.world().get::<Position>(tank).unwrap().0;
    println!("de {before:.0} a {after:.0}");
    assert!(after.z > before.z + 8.0, "no fue a buscarlo");
    assert!(after.xz().distance(home) < 72.0, "se fue de su zona");
}

/// Los mapas del repositorio dan un rato para reaccionar: nadie descubre al jugador apenas empieza.
#[test]
fn the_demo_gives_time_to_react() {
    let map = Map::demo();
    let player = &map.player;
    for unit in map.enemies.iter().filter(|unit| !unit.wrecked()) {
        let crew = unit.skill.crew().unwrap();
        let way = player.position() - unit.position();
        let look = (unit.heading + unit.turret).to_radians();
        let angle = Vec2::new(look.sin(), -look.cos()).angle_to(way).abs();
        let reach = reach(crew, player.model, 0.0, 0.0, 1.0);
        let rate = watch::suspicion(crew, way.length(), reach, 1.0, watch::attention(crew, angle));
        println!("{:?} a {:.0} m, {:.0}° de su frente: {:.0} s", unit.skill, way.length(), angle.to_degrees(), 1.0 / rate);
        assert!(1.0 / rate > 12.0);
    }
}
