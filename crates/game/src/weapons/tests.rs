//! Tiro sin ventana: el mismo código del juego contra una pared, comparado con la tabla de tiro.

use std::{f32::consts::FRAC_PI_2, sync::Arc, time::Duration};

use armor::{Armor, Part, Side, Verdict};
use avian3d::prelude::*;
use ballistics::{Environment, FiringTable, Shot};
use bevy::{math::DVec3, prelude::*, time::TimeUpdateStrategy};

use super::{projectile::ricochet, *};
use crate::{
    camera::{Follow, Orbit, Shake, aim_direction},
    controls::{CameraInput, Player},
    damage::{Damage, DamagePlugin, Dying, crash::Crash, faults::Repairs, part_of},
    physics::{PhysicsCorePlugin, TICK_RATE, ground_layers},
    scatter::Rock,
    sight::{Sight, lase, look_through, toggle},
    town::Masonry,
    vehicle::{Driver, VehiclePlugin, spawn_body},
};

#[derive(Resource, Default)]
struct Log(Vec<Impact>);

struct Range {
    app: App,
    tank: Entity,
}

impl Range {
    /// Tanque sobre una losa inclinada `tilt` grados hacia un costado, con una pared de 1 cm a `distance` metros.
    fn new(distance: f32, tilt: f32) -> Self {
        Self::with(Model::PanzerII, distance, tilt)
    }

    fn with(model: Model, distance: f32, tilt: f32) -> Self {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin))
            .add_plugins((PhysicsCorePlugin, VehiclePlugin, WeaponsPlugin, DamagePlugin))
            .init_resource::<Log>()
            .init_resource::<Sight>()
            .init_resource::<Shake>()
            .init_resource::<CameraInput>()
            .add_systems(Update, (toggle, lase, look_through).chain())
            .add_systems(Update, |mut impacts: MessageReader<Impact>, mut log: ResMut<Log>| {
                log.0.extend(impacts.read().cloned());
            })
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / TICK_RATE)));
        app.finish();
        app.cleanup();
        let tilt = Quat::from_rotation_z(tilt.to_radians());
        let floor = Transform::from_translation(tilt * Vec3::NEG_Y).with_rotation(tilt);
        let solid = |shape: Collider, place: Transform| (RigidBody::Static, shape, place, ground_layers(), Friction::new(0.8));
        app.world_mut().spawn(solid(Collider::cuboid(30.0, 2.0, 30.0), floor));
        app.world_mut().spawn(solid(Collider::cuboid(200.0, 200.0, 0.01), Transform::from_xyz(0.0, 0.0, -distance)));
        app.update();
        let start = Transform::from_translation(tilt * Vec3::Y * 0.05).with_rotation(tilt);
        let tank = spawn_body(&mut app.world_mut().commands(), Arc::new(TankSpec::of(model)), start, 0.0);
        app.world_mut().flush();
        // Sin dispersión, para medir la puntería y no la suerte.
        let mut armament = Armament::usual(model);
        armament.cannon.weapon.dispersion = 0.0;
        armament.coaxial.weapon.dispersion = 0.0;
        app.world_mut().entity_mut(tank).insert(armament);
        Self { app, tank }
    }

    fn run(&mut self, seconds: f64) {
        (0..(seconds * TICK_RATE) as usize).for_each(|_| self.app.update());
    }

    /// Dispara un tiro a donde esté apuntando y devuelve dónde pegó.
    fn shoot(&mut self) -> Impact {
        self.pull(true, false);
        self.run(0.05);
        self.pull(false, false);
        self.run(4.0);
        self.app.world().resource::<Log>().0[0].clone()
    }

    /// Apunta, dispara un tiro y devuelve dónde pegó.
    fn hit(&mut self, target: Vec3, round: usize) -> Impact {
        let mut tank = self.app.world_mut().entity_mut(self.tank);
        tank.get_mut::<Turret>().unwrap().target = Some(target);
        tank.get_mut::<Trigger>().unwrap().select = Some(round);
        self.run(5.0);
        self.pull(true, false);
        self.run(0.05);
        self.pull(false, false);
        self.run(3.0);
        let log = &self.app.world().resource::<Log>().0;
        assert_eq!(log.len(), 1, "se esperaba un solo impacto");
        log[0].clone()
    }

    /// Resultado de cada impacto que recibió un tanque.
    fn reports(&self, tank: Entity) -> Vec<Verdict> {
        let log = &self.app.world().resource::<Log>().0;
        log.iter()
            .filter(|impact| impact.target == Some(tank))
            .filter_map(|impact| Some(impact.report.as_ref()?.verdict))
            .collect()
    }

    fn integrity(&self, tank: Entity) -> f64 {
        self.app.world().get::<Damage>(tank).unwrap().condition.integrity
    }

    fn pull(&mut self, cannon: bool, coaxial: bool) {
        let mut trigger = self.app.world_mut().get_mut::<Trigger>(self.tank).unwrap();
        (trigger.main, trigger.coaxial) = (cannon, coaxial);
    }
}

/// Lo que define la fase 3: el tiro pega donde se apunta, en el tiempo y con la velocidad que dice la tabla.
#[test]
fn shots_land_where_the_firing_table_says() {
    for (round, distance) in [(0, 40.0), (0, 500.0), (0, 1000.0), (1, 300.0), (2, 800.0)] {
        let mut range = Range::new(distance, 0.0);
        let target = Vec3::new(0.02 * distance, 3.0, -distance);
        let impact = range.hit(target, round);
        let miss = (impact.point - target).truncate().length();
        let weapon = Weapon::kwk_30();
        let round = &weapon.rounds[round];
        let row = FiringTable::new(round, &Environment::default(), 1200.0).at(impact.travelled as f64).unwrap();
        println!(
            "{} a {distance} m: error {miss:.3} m, {:.3} s (tabla {:.3}), {:.0} m/s (tabla {:.0})",
            round.name,
            impact.time,
            row.time,
            impact.velocity.length(),
            row.speed
        );
        // Medio milésimo de la distancia, más un par de centímetros.
        assert!(miss < 0.02 + 0.0005 * distance, "erró por {miss} m");
        assert!((impact.time as f64 - row.time).abs() < 0.01 * row.time + 0.005);
        assert!((impact.velocity.length() as f64 - row.speed).abs() < 0.01 * row.speed + 5.0);
    }
}

#[test]
fn a_tilted_tank_still_hits() {
    let mut range = Range::new(500.0, 12.0);
    let target = Vec3::new(20.0, 4.0, -500.0);
    let miss = (range.hit(target, 0).point - target).truncate().length();
    println!("inclinado 12°: error {miss:.3} m");
    assert!(miss < 0.35);
}

#[test]
fn both_guns_keep_their_rate_and_nothing_gets_through() {
    let mut range = Range::new(200.0, 0.0);
    range.app.world_mut().get_mut::<Turret>(range.tank).unwrap().target = Some(Vec3::new(0.0, 2.0, -200.0));
    range.run(4.0);
    range.pull(true, true);
    range.run(1.0);
    range.pull(false, false);
    range.run(1.0);
    let log = &range.app.world().resource::<Log>().0;
    let cannon = log.iter().filter(|impact| impact.caliber > 0.01).count();
    // 280 y 900 tiros por minuto.
    assert_eq!((cannon, log.len() - cannon), (5, 15));
    assert!(log.iter().all(|impact| (impact.point.z + 200.0).abs() < 0.02));
    // Las dos armas pegan casi en el mismo lugar.
    assert!(log.iter().all(|impact| impact.point.x.abs() < 0.5 && (impact.point.y - 2.0).abs() < 0.3));
}

#[test]
fn only_grazing_hits_ricochet() {
    let bounce = |degrees: f32, surface| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        ricochet(Vec3::new(0.0, -sin, -cos) * 600.0, Vec3::Y, surface, Vec3::ZERO)
    };
    assert_eq!(bounce(30.0, Surface::Sand), None);
    assert_eq!(bounce(90.0, Surface::Steel), None);
    let away = bounce(4.0, Surface::Sand).unwrap();
    assert!(away.y > 0.0 && away.z < 0.0 && away.length() < 400.0);
    assert!(bounce(15.0, Surface::Steel).unwrap().y > 0.0);
}

#[test]
fn dice_are_fair_and_repeatable() {
    let (mut a, mut b) = (Dice::default(), Dice::default());
    assert_eq!(a.normal(), b.normal());
    let sample: Vec<f64> = (0..20_000).flat_map(|_| a.normal()).collect();
    let mean = sample.iter().sum::<f64>() / sample.len() as f64;
    let deviation = (sample.iter().map(|x| x * x).sum::<f64>() / sample.len() as f64).sqrt();
    assert!(mean.abs() < 0.02 && (deviation - 1.0).abs() < 0.02);
}

/// Doblando y a un ritmo de cuadros que no coincide con la simulación, el cañón dibujado no tiembla.
#[test]
fn the_gun_stays_on_target_while_turning() {
    let mut range = Range::new(150.0, 0.0);
    let target = Vec3::new(0.0, 2.0, -150.0);
    range.app.world_mut().get_mut::<Turret>(range.tank).unwrap().target = Some(target);
    range.run(2.0);
    *range.app.world_mut().get_mut::<Driver>(range.tank).unwrap() = Driver { throttle: 0.4, steer: 0.15 };
    range.run(1.5);
    range.app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 71.0)));
    // Desvío lateral a la distancia del blanco, en metros, con la torreta suavizada y sin suavizar.
    let (mut smooth, mut raw) = (Vec::new(), Vec::new());
    for _ in 0..90 {
        range.app.update();
        let world = range.app.world();
        let fraction = world.resource::<Time<Fixed>>().overstep_fraction();
        let (Tank(spec), turret, place) = (
            world.get::<Tank>(range.tank).unwrap(),
            world.get::<Turret>(range.tank).unwrap(),
            *world.get::<Transform>(range.tank).unwrap(),
        );
        for (turret, log) in [(turret.between_steps(fraction), &mut smooth), (*turret, &mut raw)] {
            let [(muzzle, axis), _] = muzzles(spec, &turret, place);
            log.push(muzzle.x + axis.x * (target.z - muzzle.z) / axis.z - target.x);
        }
    }
    let jitter = |log: &[f32]| log.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max);
    let error = smooth.iter().fold(0.0f32, |worst, x| worst.max(x.abs()));
    println!("temblor a 150 m: {:.1} cm (antes {:.1} cm), error {error:.2} m", jitter(&smooth) * 100.0, jitter(&raw) * 100.0);
    assert!(jitter(&smooth) < 0.03 && error < 0.15);
}

/// Recorrer las opciones no toca el cargador hasta que el jugador se decide.
#[test]
fn passing_over_a_round_does_not_unload_the_gun() {
    let mut armament = Armament::usual(Model::PanzerII);
    armament.cycle(1);
    armament.commit(0.6, false);
    armament.cycle(1);
    armament.commit(0.6, false);
    armament.cycle(1);
    assert!(armament.on_coaxial());
    armament.commit(1.0, false);
    assert_eq!((armament.cannon.selected(), armament.cannon.loaded()), (0, 10));
    // De la ametralladora a la misma munición: sigue cargada.
    armament.cycle(1);
    armament.commit(1.0, false);
    assert_eq!((armament.slot(), armament.cannon.loaded()), (0, 10));
    // Al quedarse en otra, empieza el cambio.
    armament.cycle(-1);
    armament.cycle(-1);
    armament.commit(1.0, false);
    assert_eq!((armament.slot(), armament.cannon.selected()), (2, 2));
    assert!(armament.cannon.progress().is_some());
}

/// Girando a fondo, mucho más rápido que la manivela, la torreta no se va con el casco.
#[test]
fn the_turret_holds_its_aim_when_the_hull_turns() {
    let mut range = Range::new(400.0, 0.0);
    let target = Vec3::new(0.0, 2.0, -400.0);
    range.app.world_mut().get_mut::<Turret>(range.tank).unwrap().target = Some(target);
    range.run(2.0);
    let heading = |range: &Range| range.app.world().get::<Rotation>(range.tank).unwrap().0 * Vec3::NEG_Z;
    let before = heading(&range);
    *range.app.world_mut().get_mut::<Driver>(range.tank).unwrap() = Driver { throttle: 0.0, steer: 1.0 };
    let mut worst = 0.0f32;
    for _ in 0..(2.0 * TICK_RATE) as usize {
        range.app.update();
        let world = range.app.world();
        let Tank(spec) = world.get::<Tank>(range.tank).unwrap();
        let place = Transform::from_translation(world.get::<Position>(range.tank).unwrap().0)
            .with_rotation(world.get::<Rotation>(range.tank).unwrap().0);
        let [(muzzle, axis), _] = muzzles(spec, world.get::<Turret>(range.tank).unwrap(), place);
        let wanted = target - muzzle;
        worst = worst.max(axis.xz().angle_to(wanted.xz()).abs().to_degrees());
    }
    let turned = heading(&range).angle_between(before).to_degrees();
    println!("el casco giró {turned:.0}° y el cañón se apartó {worst:.2}°");
    assert!(turned > 40.0 && worst < 0.05);
}

/// Pone un Sherman de costado a `distance` metros del Panzer.
fn with_sherman(distance: f32) -> (Range, Entity) {
    let mut range = Range::new(90.0, 0.0);
    let place = Transform::from_xyz(0.0, 0.05, -distance).with_rotation(Quat::from_rotation_y(FRAC_PI_2));
    let world = range.app.world_mut();
    let sherman = spawn_body(&mut world.commands(), Arc::new(TankSpec::sherman()), place, 0.0);
    world.flush();
    world.entity_mut(sherman).insert(Damage::new(Arc::new(Armor::sherman())));
    let mut panzer = world.entity_mut(range.tank);
    panzer.insert((Player, Damage::new(Arc::new(Armor::panzer_ii()))));
    panzer.get_mut::<Turret>().unwrap().target = Some(Vec3::new(0.0, 1.4, -distance));
    range.run(5.0);
    (range, sherman)
}

/// De cerca y de costado: la común no pasa pero desgasta, y la de tungsteno termina con el Sherman.
#[test]
fn a_sherman_is_worn_down_and_then_destroyed() {
    let (mut range, sherman) = with_sherman(12.0);
    range.pull(true, false);
    range.run(1.5);
    range.pull(false, false);
    range.run(0.5);
    let verdicts: Vec<_> = range.reports(sherman);
    assert!(verdicts.len() >= 5, "{verdicts:?}");
    assert!(verdicts.iter().all(|verdict| *verdict != Verdict::Penetrated), "{verdicts:?}");
    let left = range.integrity(sherman);
    assert!((50.0..95.0).contains(&left), "queda {left}");

    range.app.world_mut().get_mut::<Trigger>(range.tank).unwrap().select = Some(1);
    range.run(8.0);
    range.pull(true, false);
    range.run(20.0);
    assert!(range.reports(sherman).contains(&Verdict::Penetrated));
    assert_eq!(range.integrity(sherman), 0.0);
    assert!(range.app.world().get::<Dying>(sherman).is_some());
    assert_eq!(range.integrity(range.tank), 100.0);
}

/// El tanque del jugador se destruye igual que los otros.
#[test]
fn the_player_can_be_destroyed() {
    let (mut range, _) = with_sherman(40.0);
    let (tank, gun) = (range.tank, Armament::usual(Model::PanzerII).cannon);
    for i in 0..60 {
        let from = DVec3::new(20.0, 1.0, -1.0 + 0.03 * i as f64);
        let shot = Shot::fire(&gun.weapon.rounds[1], from, DVec3::NEG_X, DVec3::ZERO);
        range.app.world_mut().spawn(Projectile::new(
            Entity::PLACEHOLDER,
            &gun.weapon.rounds[1],
            gun.penetrator(1),
            shot,
            true,
            0.5,
        ));
        range.run(0.05);
    }
    range.run(30.0);
    assert!(range.reports(tank).contains(&Verdict::Penetrated));
    assert_eq!(range.integrity(tank), 0.0);
    assert!(range.app.world().get::<Dying>(tank).is_some());
}

#[test]
fn model_parts_are_recognised_by_name() {
    assert_eq!(part_of("Hull"), Some((Part::Hull, None)));
    assert_eq!(part_of("Link_L_012"), Some((Part::Track, Some(Side::Left))));
    assert_eq!(part_of("Wheel_R3"), Some((Part::Wheel, Some(Side::Right))));
    assert_eq!(part_of("Material.001"), None);
}

/// Entra a la mira apuntando a un lugar, con una distancia puesta, y tira. Devuelve dónde pegó.
fn through_the_sight(distance: f32, dial: f32, round: usize, tilt: f32) -> (Range, Impact) {
    let (mut range, _) = at_the_sight(Model::PanzerII, distance, round, tilt);
    range.app.world_mut().resource_mut::<Sight>().range = dial;
    range.run(3.0);
    let impact = range.shoot();
    (range, impact)
}

/// Apunta desde afuera a un punto y entra a la mira. Devuelve el punto.
fn at_the_sight(model: Model, distance: f32, round: usize, tilt: f32) -> (Range, Vec3) {
    let mut range = Range::with(model, distance, tilt);
    range.app.world_mut().entity_mut(range.tank).insert(Player);
    range.app.world_mut().spawn((Orbit { yaw: 0.0, pitch: 0.2, distance: 10.0 }, Follow::default(), Transform::default()));
    let target = Vec3::new(3.0, 4.0, -distance);
    let mut tank = range.app.world_mut().entity_mut(range.tank);
    tank.get_mut::<Turret>().unwrap().target = Some(target);
    tank.get_mut::<Trigger>().unwrap().select = Some(round);
    range.run(5.0);
    range.app.insert_resource(CameraInput { sight: true, ..default() });
    range.app.update();
    range.app.insert_resource(CameraInput::default());
    let sight = range.app.world().resource::<Sight>();
    assert!(sight.active);
    assert!((sight.range - distance).abs() <= 25.0 || distance > 1200.0, "estimó {} m", sight.range);
    (range, target)
}

/// En la mira del Tiger, que tiene las dos cosas, el aumento y la distancia van por separado; la rueda es de la distancia.
#[test]
fn zoom_and_range_have_their_own_buttons() {
    let (mut range, _) = at_the_sight(Model::Tiger, 400.0, 0, 0.0);
    let mut press = |input: CameraInput| {
        range.app.insert_resource(input);
        range.app.update();
        let sight = range.app.world().resource::<Sight>();
        (sight.range, sight.wide)
    };
    assert_eq!(press(CameraInput { zoom: 1, ..default() }), (400.0, false));
    assert_eq!(press(CameraInput { range: 1, ..default() }), (500.0, false));
    assert_eq!(press(CameraInput { zoom: -1, ..default() }), (500.0, true));
    assert_eq!(press(CameraInput { wheel: -1, ..default() }), (400.0, true));
}

/// Lo que define la fase 5: con la distancia correcta se le pega a un Sherman a 800 m; con una equivocada, no.
#[test]
fn the_right_range_hits_a_sherman_at_800_metres() {
    let off = |distance, dial, round, tilt| {
        let impact = through_the_sight(distance, dial, round, tilt).1;
        impact.point - Vec3::new(3.0, 4.0, -distance)
    };
    for (round, name) in ["Pzgr. 39", "Pzgr. 40", "Sprgr. 39", "MG 34"].into_iter().enumerate() {
        for distance in [100.0, 400.0, 800.0] {
            let miss = off(distance, distance, round, 0.0);
            println!("{name} a {distance} m: {:+.2} m de costado y {:+.2} m de alto", miss.x, miss.y);
            // La mira está a 30 cm del cañón y paralela a él: ese corrimiento queda.
            assert!(miss.x.abs() < 0.9 && miss.y.abs() < 0.5, "{name} a {distance} m: {miss}");
        }
    }
    let near = through_the_sight(100.0, 100.0, 0, 0.0).1.point.x - 3.0;
    assert!((-0.40..-0.20).contains(&near), "corrimiento {near}");
    // El Sherman mide 2,7 m de alto.
    assert!(off(800.0, 600.0, 0, 0.0).y < -2.0 && off(800.0, 1000.0, 0, 0.0).y > 2.0);
}

/// Al salir, la cámara queda mirando al mismo lugar y el artillero vuelve a estimar la distancia.
#[test]
fn leaving_the_sight_keeps_the_aim() {
    let (mut range, _) = through_the_sight(400.0, 400.0, 0, 0.0);
    range.app.insert_resource(CameraInput { sight: true, ..default() });
    range.app.update();
    let world = range.app.world_mut();
    assert!(!world.resource::<Sight>().active && world.get::<Armament>(range.tank).unwrap().sight.is_none());
    let place = *world.get::<Transform>(range.tank).unwrap();
    let orbit = *world.query::<&Orbit>().single(world).unwrap();
    let rotation = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0);
    let view = Transform::from_translation(place.translation + Vec3::Y * 2.1 + rotation * Vec3::Z * 10.0).with_rotation(rotation);
    let ahead = aim_direction(&view);
    let seen = view.translation + ahead * (-400.0 - view.translation.z) / ahead.z;
    assert!((seen - Vec3::new(3.0, 4.0, -400.0)).length() < 0.6, "{seen}");
}

/// El stick mueve la mira parejo, sin pasar la velocidad de la manivela, y al soltarlo se detiene enseguida.
#[test]
fn the_sight_follows_the_stick_and_stops() {
    let (mut range, _) = through_the_sight(400.0, 400.0, 0, 0.0);
    let yaw = |range: &Range| range.app.world().get::<Turret>(range.tank).unwrap().yaw.to_degrees();
    let start = yaw(&range);
    for _ in 0..240 {
        range.app.insert_resource(CameraInput { fine: Vec2::new(0.28 / TICK_RATE as f32, 0.0), ..default() });
        range.app.update();
    }
    let turned = yaw(&range) - start;
    range.app.insert_resource(CameraInput::default());
    range.run(1.0);
    let coasted = yaw(&range) - start - turned;
    assert!((20.0..24.1).contains(&turned), "giró {turned}°");
    assert!(coasted.abs() < 1.6, "siguió {coasted}°");
}

/// La dotación que muestra el editor es la de los datos de cada arma, y la del mapa llega al tanque.
#[test]
fn the_map_decides_the_ammunition() {
    use map::Map;
    let mut unit = Map::demo().player;
    for model in Model::ALL {
        unit.change_model(model);
        let (usual, same) = (Armament::usual(model), Armament::of(&unit));
        assert_eq!([0, 1, 2, 3].map(|slot| same.remaining(slot)), [0, 1, 2, 3].map(|slot| usual.remaining(slot)), "{model:?}");
        let stowage = &model.sheet().stowage;
        assert_eq!([stowage[0].step, stowage[1].step], [usual.cannon.weapon.magazine, usual.coaxial.weapon.magazine]);
        assert_eq!(stowage[0].capacity, unit.shells());
    }
    unit.change_model(Model::PanzerII);
    let stowage = &Model::PanzerII.sheet().stowage;

    unit.set_rounds(&stowage[0], "Pzgr. 39", 0);
    unit.set_rounds(&stowage[0], "Pzgr. 40", 120);
    unit.set_rounds(&stowage[1], "SmK", 300);
    let armament = Armament::of(&unit);
    assert_eq!([0, 1, 2, 3].map(|slot| armament.remaining(slot)), [0, 120, 60, 300]);
    assert_eq!(armament.slot(), 1);
}

/// Rayas de la mira del Sherman: cientos de yardas y minutos de arco por debajo de la cruz. Son las de `tools/textures/build_sight.py`.
const LINES: [(f64, f64); 9] = [
    (4.0, 16.7),
    (8.0, 34.7),
    (12.0, 54.1),
    (16.0, 75.0),
    (20.0, 97.7),
    (24.0, 122.3),
    (28.0, 149.0),
    (32.0, 178.0),
    (42.0, 261.5),
];

/// Cada raya queda sobre el blanco justo cuando el cañón tiene la elevación que pide esa distancia.
#[test]
fn the_lines_of_the_sherman_sight_match_its_shells() {
    let gun = Armament::usual(Model::Sherman).cannon.weapon;
    let table = FiringTable::new(gun.round("M61").unwrap(), &Environment::default(), 4000.0);
    for (hundreds, minutes) in LINES {
        let needed = table.at(hundreds * 91.44).unwrap().elevation.to_degrees() * 60.0;
        assert!((needed - minutes).abs() < 0.4, "{hundreds}: {needed:.1}")
    }
    // La explosiva y la maciza caen distinto, pero de cerca sirven las mismas rayas: menos de medio metro a 800 yardas.
    for name in ["M72", "M48"] {
        let table = FiringTable::new(gun.round(name).unwrap(), &Environment::default(), 1000.0);
        let off = (table.at(731.5).unwrap().elevation.to_degrees() * 60.0 - 34.7).to_radians() / 60.0 * 731.5;
        println!("{name} a 800 yardas: {off:.2} m");
        assert!(off.abs() < 0.6);
    }
}

/// Al entrar, el Sherman sigue apuntando a lo mismo con el cañón ya levantado; el jugador lo maneja con la cruz.
#[test]
fn the_sherman_hits_what_its_sight_shows() {
    for (round, name) in ["M61", "M72", "M48", "M1919A4"].into_iter().enumerate() {
        for distance in [100.0, 400.0, 800.0] {
            let (mut range, target) = at_the_sight(Model::Sherman, distance, round, 0.0);
            range.run(3.0);
            let miss = range.shoot().point - target;
            println!("{name} a {distance} m: {:+.2} m de costado y {:+.2} m de alto", miss.x, miss.y);
            assert!(miss.x.abs() < 0.9 && miss.y.abs() < 0.6, "{name} a {distance} m: {miss}");
        }
    }
    // La cruz es el eje del cañón: mirando 34,7 minutos por encima del blanco, la raya del 8 queda sobre él.
    let (range, target) = at_the_sight(Model::Sherman, 731.5, 0, 0.0);
    let world = range.app.world();
    let (turret, place) = (world.get::<Turret>(range.tank).unwrap(), world.get::<Transform>(range.tank).unwrap());
    let spec = TankSpec::sherman();
    let eye = gun_pose(&spec.turret, turret, *place) * Transform::from_xyz(0.23, 0.0, -0.42);
    let toward = (target - eye.translation).normalize();
    let above = (eye.forward().y.asin() - toward.y.asin()).to_degrees() * 60.0;
    assert!((above - 34.7).abs() < 1.0, "{above:.1} minutos");
}

/// Al salir de la mira del Sherman la cámara queda en el mismo blanco, no en el cielo de arriba.
#[test]
fn leaving_the_sherman_sight_keeps_the_aim() {
    let (mut range, target) = at_the_sight(Model::Sherman, 800.0, 0, 0.0);
    range.run(1.0);
    range.app.insert_resource(CameraInput { sight: true, ..default() });
    range.app.update();
    let world = range.app.world_mut();
    let focus = world.get::<Transform>(range.tank).unwrap().translation + Vec3::Y * TankSpec::sherman().camera.0;
    let orbit = *world.query::<&Orbit>().single(world).unwrap();
    let rotation = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0);
    let view = Transform::from_translation(focus + rotation * Vec3::Z * orbit.distance).with_rotation(rotation);
    let ahead = aim_direction(&view);
    let seen = view.translation + ahead * (target.z - view.translation.z) / ahead.z;
    assert!((seen - target).length() < 1.5, "{seen}");
}

/// Se carga de a un tiro: después de disparar hay que esperar.
#[test]
fn the_sherman_reloads_after_every_shot() {
    let mut range = Range::with(Model::Sherman, 90.0, 0.0);
    range.app.world_mut().get_mut::<Turret>(range.tank).unwrap().target = Some(Vec3::new(0.0, 3.0, -90.0));
    range.run(3.0);
    range.pull(true, false);
    range.run(14.0);
    // Uno enseguida y uno cada 4,5 s.
    assert_eq!(range.app.world().resource::<Log>().0.len(), 4);
    let armament = range.app.world().get::<Armament>(range.tank).unwrap();
    assert_eq!([0, 1, 2, 3].map(|slot| armament.remaining(slot)), [23, 18, 45, 4750]);
}

/// La mira del Abrams: alcanza con poner la marca sobre el blanco, a cualquier distancia y con cualquier munición.
#[test]
fn the_abrams_hits_where_its_mark_is() {
    for (round, name) in ["M829A1", "M830A1", "M240"].into_iter().enumerate() {
        for (distance, tilt) in [(100.0, 0.0), (800.0, 0.0), (800.0, 6.0), (1900.0, 0.0)] {
            if round == 2 && distance > 1000.0 {
                continue;
            }
            let (mut range, target) = at_the_sight(Model::Abrams, distance, round, tilt);
            range.run(3.0);
            let sight = range.app.world().resource::<Sight>();
            // Midió la pared, no la estimación de quien entra.
            assert!((sight.range - distance).abs() < 8.0 && sight.ready, "{} m, listo: {}", sight.range, sight.ready);
            let miss = range.shoot().point - target;
            println!("{name} a {distance} m, inclinado {tilt}°: {:+.2} m de costado y {:+.2} m de alto", miss.x, miss.y);
            assert!(miss.xy().length() < 0.35 + distance * 0.0003, "{name} a {distance} m: {miss}");
        }
    }
}

/// Con el blanco en marcha, la computadora adelanta el cañón lo que hace falta; el jugador solo lo sigue con la marca.
#[test]
fn the_abrams_leads_a_moving_target() {
    let (mut range, _) = at_the_sight(Model::Abrams, 1200.0, 0, 0.0);
    let start = Vec3::new(-40.0, 4.0, -1000.0);
    let speed = 8.0;
    let target = range
        .app
        .world_mut()
        .spawn((
            RigidBody::Kinematic,
            Collider::cuboid(5.0, 2.5, 2.0),
            Transform::from_translation(start),
            LinearVelocity(Vec3::X * speed),
            crate::tank::TankModel::new(Model::Sherman),
            crate::physics::tank_layers(),
        ))
        .id();
    // Lo sigue como lo haría el jugador, con la marca siempre en el medio.
    let follow = |range: &mut Range, seconds: f64| {
        for _ in 0..(seconds * TICK_RATE) as usize {
            let world = range.app.world_mut();
            let place = world.get::<Transform>(target).unwrap().translation;
            let (turret, tank) = (world.get::<Turret>(range.tank).unwrap(), world.get::<Transform>(range.tank).unwrap());
            let spec = TankSpec::m1a2().turret;
            let position = spec.sight.unwrap().position;
            let eye = gun_pose(&TankSpec::m1a2().turret, &turret.level(), *tank).transform_point(position.into());
            world.resource_mut::<Sight>().look_at(place - eye);
            range.app.update();
        }
    };
    follow(&mut range, 5.0);
    range.pull(true, false);
    follow(&mut range, 0.05);
    range.pull(false, false);
    follow(&mut range, 1.5);
    let impact = range.app.world().resource::<Log>().0[0].clone();
    // Sin el modelo que se ve, el tiro sigue hasta la pared: se mira por dónde cruzó la distancia del blanco.
    let part = start.z / impact.point.z;
    let miss = impact.point.x * part - (start.x + speed * (5.0 + impact.time * part));
    println!("cruzó a {miss:+.2} m del centro");
    assert!(miss.abs() < 0.6);
}

/// Con tres opciones en vez de cuatro, la tecla 4 sigue siendo la ametralladora.
#[test]
fn the_last_key_is_always_the_machine_gun() {
    let mut armament = Armament::usual(Model::Abrams);
    assert_eq!(armament.slots(), 3);
    armament.choose(3, 0.0);
    assert!(armament.on_coaxial());
}

/// En el Abrams, los botones del aumento y la rueda lo cambian: para atrás, 3; para adelante, 10. Los de la distancia no hacen nada,
/// porque la mide el láser.
#[test]
fn the_abrams_sight_zooms_and_ignores_the_range_buttons() {
    let (mut range, _) = at_the_sight(Model::Abrams, 800.0, 0, 0.0);
    let presses = [
        (CameraInput { zoom: -1, ..default() }, true),
        (CameraInput { range: 1, ..default() }, true),
        (CameraInput { zoom: 1, ..default() }, false),
        (CameraInput { wheel: -1, ..default() }, true),
        (CameraInput { wheel: 1, ..default() }, false),
    ];
    for (input, wide) in presses {
        range.app.insert_resource(input);
        range.app.update();
        range.app.insert_resource(CameraInput::default());
        range.run(0.1);
        assert_eq!(range.app.world().resource::<Sight>().wide, wide);
    }
}

/// La mira del Tiger: la misma idea que la del Panzer II, con el disco cada 100 m y hasta mucho más lejos.
#[test]
fn the_tiger_hits_with_the_right_range() {
    for (round, name) in ["88 mm Pzgr. 39", "88 mm Pzgr. 40", "88 mm Sprgr.", "MG 34"].into_iter().enumerate() {
        for distance in [100.0, 800.0, 1900.0] {
            if round == 3 && distance > 1200.0 {
                continue;
            }
            let (mut range, target) = at_the_sight(Model::Tiger, distance, round, 0.0);
            range.run(3.0);
            let mut miss = range.shoot().point - target;
            println!("{name} a {distance} m: {:+.2} m de costado y {:+.2} m de alto", miss.x, miss.y);
            // La mira está a la izquierda del cañón, y la ametralladora, a la derecha: los tiros van paralelos. El resto es dispersión.
            miss.x -= if round == 3 { 1.0 } else { 0.54 };
            assert!(miss.xy().length() < 0.3 + distance * 0.0010, "{name} a {distance} m: {miss}");
        }
    }
}

/// Con el mismo botón que afuera acomoda la cámara se cambia el aumento, y los de la distancia mueven el disco de a 100 m.
#[test]
fn the_tiger_sight_has_two_zooms_and_a_long_scale() {
    let (mut range, _) = at_the_sight(Model::Tiger, 800.0, 0, 0.0);
    let mut press = |input: CameraInput| {
        range.app.insert_resource(input);
        range.app.update();
        range.app.insert_resource(CameraInput::default());
        range.run(0.1);
        let sight = range.app.world().resource::<Sight>();
        (sight.wide, sight.range)
    };
    assert_eq!(press(CameraInput { recenter: true, ..default() }), (false, 800.0));
    assert_eq!(press(CameraInput { recenter: true, ..default() }), (true, 800.0));
    assert_eq!(press(CameraInput { range: 2, ..default() }), (true, 1000.0));
    assert_eq!(press(CameraInput { range: 90, ..default() }), (true, 4000.0));
    // Con la ametralladora elegida, la escala termina antes.
    let (mut range, _) = at_the_sight(Model::Tiger, 800.0, 3, 0.0);
    range.app.insert_resource(CameraInput { range: 90, ..default() });
    range.app.update();
    assert_eq!(range.app.world().resource::<Sight>().range, 1200.0);
}

/// Rompe una pieza del tanque de la prueba.
fn smash(range: &mut Range, name: &str) {
    let mut damage = range.app.world_mut().get_mut::<Damage>(range.tank).unwrap();
    let part = damage.armor.components.iter().position(|part| part.name == name).unwrap();
    damage.condition.health[part] = 0.0;
}

/// Las averías se sienten en el tanque del jugador y se van cuando la tripulación termina: torreta trabada, cañón mudo y mira rota.
#[test]
fn broken_parts_stop_working_until_the_crew_fixes_them() {
    let mut range = Range::with(Model::Tiger, 400.0, 0.0);
    let armor = Arc::new(Armor::tiger());
    range.app.world_mut().entity_mut(range.tank).insert((Player, Damage::new(armor), Repairs::default()));
    range.app.world_mut().spawn((Transform::default(), Orbit { yaw: 0.0, pitch: 0.0, distance: 9.0 }, Follow::default()));
    let yaw = |range: &Range| range.app.world().get::<Turret>(range.tank).unwrap().yaw;
    let shots = |range: &Range| range.app.world().resource::<Log>().0.len();
    let inside = |range: &mut Range| {
        range.app.insert_resource(CameraInput { sight: true, ..default() });
        range.app.update();
        range.app.insert_resource(CameraInput::default());
        range.app.world().resource::<Sight>().active
    };
    assert!(inside(&mut range));
    ["anillo de la torreta", "cierre del cañón", "mira del artillero"].iter().for_each(|name| smash(&mut range, name));
    range.run(0.1);
    // Lo saca de la mira y no lo deja volver.
    assert!(!range.app.world().resource::<Sight>().active);
    assert!(!inside(&mut range));
    let before = yaw(&range);
    range.app.world_mut().get_mut::<Turret>(range.tank).unwrap().target = Some(Vec3::new(-200.0, 2.0, -200.0));
    range.pull(true, false);
    range.run(3.0);
    assert_eq!((yaw(&range), shots(&range)), (before, 0));
    // La ametralladora no tiene nada roto.
    range.pull(false, true);
    range.run(0.5);
    range.pull(false, false);
    range.run(1.5);
    assert!(shots(&range) > 0);
    // Apunta donde no hay pared: que salió el tiro se nota en que está recargando.
    let reloading = |range: &Range| range.app.world().get::<Armament>(range.tank).unwrap().cannon.progress().is_some();
    assert!(!reloading(&range));

    range.run(20.0);
    assert!(yaw(&range) > 0.5, "la torreta sigue trabada en {}", yaw(&range));
    assert!(inside(&mut range));
    range.pull(true, false);
    range.run(1.0);
    assert!(reloading(&range), "el cañón no volvió a tirar");
    assert!(range.app.world().get::<Repairs>(range.tank).unwrap().jobs.is_empty());
}

/// Choca a `speed` km/h contra una pared de lo que sea, con la torreta hacia adelante o hacia atrás, y devuelve los golpes y cómo quedó.
fn ram(model: Model, wall: impl Bundle, speed: f32, backwards: bool) -> (Vec<Crash>, Damage) {
    #[derive(Resource, Default)]
    struct Blows(Vec<Crash>);
    let mut range = Range::with(model, 90.0, 0.0);
    range.app.init_resource::<Blows>().add_systems(Update, |mut crashes: MessageReader<Crash>, mut blows: ResMut<Blows>| {
        blows.0.extend(crashes.read().cloned());
    });
    let armor = match model {
        Model::PanzerII => Armor::panzer_ii(),
        Model::Tiger => Armor::tiger(),
        Model::Sherman => Armor::sherman(),
        Model::Abrams => Armor::m1a2(),
    };
    range.app.world_mut().entity_mut(range.tank).insert(Damage::new(Arc::new(armor)));
    if backwards {
        range.app.world_mut().get_mut::<Turret>(range.tank).unwrap().yaw = std::f32::consts::PI;
    }
    range.run(1.0);
    let world = range.app.world_mut();
    // Bien cerca: nadie acelera, y el tanque frena solo.
    let spec = TankSpec::of(model);
    let muzzle = spec.turret.barrel.1 - spec.turret.pivot.2 - spec.turret.gun_pivot.2;
    let reach = if backwards { spec.length() / 2.0 } else { muzzle.max(spec.length() / 2.0) };
    let place = Transform::from_xyz(0.0, 2.0, world.get::<Position>(range.tank).unwrap().z - reach - 0.8);
    world.spawn((RigidBody::Static, Collider::cuboid(12.0, 4.0, 1.0), place, ground_layers(), wall));
    world.get_mut::<LinearVelocity>(range.tank).unwrap().0 = Vec3::NEG_Z * speed / 3.6;
    range.run(1.5);
    let world = range.app.world_mut();
    let blows = std::mem::take(&mut world.resource_mut::<Blows>().0);
    (blows, world.entity_mut(range.tank).take::<Damage>().unwrap())
}

/// De a poco no pasa nada; a fondo contra una roca se rompe el tren de rodaje; una pared duele menos, y el borde del mapa, nada.
#[test]
fn crashes_hurt_according_to_their_energy() {
    let worst = |damage: &Damage, kind: fn(armor::Kind) -> bool| {
        let parts = damage.armor.components.iter().zip(&damage.condition.health);
        parts.filter(|(part, _)| part.exposed && kind(part.kind)).map(|(_, &health)| health).fold(1.0, f64::min)
    };
    let tracks = |damage: &Damage| worst(damage, |kind| matches!(kind, armor::Kind::Track(_)));
    let gun = |damage: &Damage| worst(damage, |kind| kind == armor::Kind::Gun);
    for (model, fast) in [(Model::PanzerII, 27.0), (Model::Tiger, 24.0), (Model::Sherman, 25.0), (Model::Abrams, 48.0)] {
        let (slow, unharmed) = ram(model, Rock, 6.0, true);
        assert!(unharmed.condition.health.iter().all(|&health| health == 1.0), "{model:?} despacio: {slow:?}");
        let (blows, rock) = ram(model, Rock, fast, true);
        let (soft, wall) = ram(model, Masonry, fast, true);
        let (_, poked) = ram(model, Rock, fast, false);
        println!(
            "{model:?} a {fast} km/h: roca {:.0?} J/kg, oruga {:.2}, integridad {:.0}; pared {:.0?} J/kg, oruga {:.2}, integridad {:.0}; con el cañón adelante {:.2}, integridad {:.0}",
            blows.iter().map(|blow| blow.severity).collect::<Vec<_>>(),
            tracks(&rock),
            rock.condition.integrity,
            soft.iter().map(|blow| blow.severity).collect::<Vec<_>>(),
            tracks(&wall),
            wall.condition.integrity,
            gun(&poked),
            poked.condition.integrity,
        );
        assert_eq!(blows.len(), 1, "{model:?}: un choque es un solo golpe");
        assert!(tracks(&rock) < 0.6 && tracks(&wall) > tracks(&rock));
        assert!(rock.condition.fate.is_none() && rock.condition.integrity > 25.0);
        // Al Panzer II el cañón no le sobresale.
        assert!(model == Model::PanzerII || gun(&poked) < 0.65);
        assert!(ram(model, (), fast, true).0.is_empty());
    }
}

/// En un choque entre dos tanques, el liviano la pasa mucho peor.
#[test]
fn the_light_tank_gets_the_worst_of_it() {
    let (mut range, sherman) = with_sherman(4.4);
    range.app.world_mut().get_mut::<LinearVelocity>(range.tank).unwrap().0 = Vec3::NEG_Z * 7.5;
    range.run(1.5);
    let (panzer, other) = (range.integrity(range.tank), range.integrity(sherman));
    println!("a fondo contra el costado de un Sherman: Panzer II {panzer:.1}, Sherman {other:.1}");
    assert!(panzer < 97.0 && other > 98.0);
}
