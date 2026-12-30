//! Validación contra los valores de referencia de la sección 6 de `CLAUDE.md`.

use ballistics::{Environment, FiringTable, Kind, Round, Shot, Weapon, drag_coefficient, scatter};
use glam::DVec3;

const NORTH: DVec3 = DVec3::NEG_Z;

fn round(name: &str) -> Round {
    Weapon::kwk_30().round(name).expect("munición").clone()
}

/// Tira horizontal hacia el norte y devuelve el estado a esa distancia.
fn fire(round: &Round, environment: &Environment, range: f64) -> Shot {
    Shot::fire(round, DVec3::ZERO, NORTH, DVec3::ZERO).at_range(environment, range).expect("no llegó")
}

/// Compara con menos de 3 % de error, más el redondeo de la tabla publicada.
#[track_caller]
fn close(what: &str, value: f64, expected: f64, rounding: f64) {
    let error = (value - expected).abs();
    println!("{what:<34} {value:>9.3}  tabla {expected:>8.2}  error {:.1} %", 100.0 * error / expected);
    assert!(error <= 0.03 * expected + rounding / 2.0, "{what}: {value} contra {expected}");
}

#[test]
fn matches_the_reference_trajectories() {
    // (distancia, tiempo, velocidad, caída, elevación en grados)
    let solid = [
        (100.0, 0.13, 720.0, 0.09, 0.05),
        (300.0, 0.44, 609.0, 0.86, 0.16),
        (500.0, 0.79, 509.0, 2.70, 0.31),
        (800.0, 1.47, 388.0, 8.54, 0.61),
        (1200.0, 2.67, 300.0, 26.0, 1.24),
    ];
    let tungsten = [
        (100.0, 0.10, 941.0, 0.05, 0.0),
        (300.0, 0.34, 747.0, 0.51, 0.0),
        (500.0, 0.64, 579.0, 1.69, 0.0),
        (800.0, 1.29, 384.0, 5.97, 0.0),
    ];
    for (name, rows) in [("Pzgr. 39", &solid[..]), ("Pzgr. 40", &tungsten[..])] {
        let round = round(name);
        let environment = Environment::default();
        let table = FiringTable::new(&round, &environment, 1200.0);
        for &(range, time, speed, drop, elevation) in rows {
            let shot = fire(&round, &environment, range);
            close(&format!("{name} {range} m, tiempo"), shot.time, time, 0.01);
            close(&format!("{name} {range} m, velocidad"), shot.velocity.length(), speed, 1.0);
            close(&format!("{name} {range} m, caída"), -shot.position.y, drop, 0.01);
            if elevation > 0.0 {
                let solution = table.at(range).unwrap();
                close(&format!("{name} {range} m, elevación"), solution.elevation.to_degrees(), elevation, 0.01);
            }
        }
    }
}

/// Comprobación independiente: la espoleta de autodestrucción corresponde a unos 2.000 m.
#[test]
fn explosive_round_reaches_two_kilometres_as_its_fuse_burns_out() {
    let round = round("Sprgr. 39");
    let (shortest, longest) = round.self_destruct.unwrap();
    let solution = FiringTable::new(&round, &Environment::default(), 2000.0).at(2000.0).unwrap();
    println!("Sprgr. a 2.000 m: {:.2} s", solution.time);
    assert!((shortest..=longest).contains(&solution.time));
}

/// El factor de forma reproduce la perforación publicada: P ∝ v^1,43.
#[test]
fn speed_loss_explains_the_published_penetration() {
    for name in ["Pzgr. 39", "Pzgr. 40"] {
        let round = round(name);
        let [(near, thick), (far, thin)] = round.penetration[..] else { panic!("faltan datos") };
        let speed = |range| fire(&round, &Environment::default(), range).velocity.length();
        let predicted = thick * (speed(far) / speed(near)).powf(1.43);
        close(&format!("{name}, perforación a {far} m"), predicted, thin, 0.0);
    }
}

#[test]
fn crosswind_pushes_the_round_downwind() {
    let windy = Environment { wind: DVec3::X * 5.0, ..Default::default() };
    close("viento de 5 m/s a 1.000 m", fire(&round("Pzgr. 39"), &windy, 1000.0).position.x, 3.7, 0.1);
    let head = Environment { wind: DVec3::Z * 10.0, ..Default::default() };
    let calm = fire(&round("Pzgr. 39"), &Environment::default(), 1000.0);
    assert!(fire(&round("Pzgr. 39"), &head, 1000.0).velocity.length() < calm.velocity.length());
}

#[test]
fn earth_rotation_deflects_to_the_right_in_the_north() {
    let deflection = |latitude, range| {
        let environment = Environment { latitude: Some(latitude), ..Default::default() };
        fire(&round("Pzgr. 39"), &environment, range).position.x
    };
    // Cálculo independiente para tiro tendido: 2·Ω·sen(latitud)·∫t dx, con los tiempos del tiro sin rotación.
    let expected = |range: f64| {
        let mut shot = Shot::fire(&round("Pzgr. 39"), DVec3::ZERO, NORTH, DVec3::ZERO);
        let mut integral = 0.0;
        while -shot.position.z < range {
            let before = shot;
            shot.advance(&Environment::default(), 0.0005);
            integral += (before.time + shot.time) / 2.0 * (before.position.z - shot.position.z);
        }
        2.0 * 7.2921e-5 * 35f64.to_radians().sin() * integral
    };
    for range in [500.0, 1200.0] {
        close(&format!("Coriolis a {range} m, en cm"), 100.0 * deflection(35.0, range), 100.0 * expected(range), 0.0);
    }
    assert!(deflection(-35.0, 1200.0) < 0.0);
    // Hacia el este, la rotación aligera el proyectil y cae un poco menos.
    let spinning = Environment { latitude: Some(0.0), ..Default::default() };
    let east = |environment| {
        Shot::fire(&round("Pzgr. 39"), DVec3::ZERO, DVec3::X, DVec3::ZERO).at_range(environment, 1000.0).unwrap().position.y
    };
    assert!(east(&spinning) > east(&Environment::default()));
}

#[test]
fn air_follows_the_standard_atmosphere() {
    let environment = Environment::default();
    let (density, sound) = environment.air(0.0);
    assert!((density - 1.225).abs() < 0.001 && (sound - 340.3).abs() < 0.1);
    let (density, sound) = environment.air(2000.0);
    assert!((density - 1.007).abs() < 0.002 && (sound - 332.5).abs() < 0.2, "{density} {sound}");
    // Con calor el aire es menos denso y el tiro cae menos.
    let hot = Environment { temperature: 40.0, ..Default::default() };
    let round = round("Pzgr. 39");
    assert!(fire(&round, &hot, 1000.0).position.y > fire(&round, &environment, 1000.0).position.y);
}

/// Sin aire tiene que salir la parábola de los libros.
#[test]
fn without_air_it_is_a_parabola() {
    let vacuum = Environment { pressure: 0.0, ..Default::default() };
    let mut shot = Shot::fire(&round("Pzgr. 39"), DVec3::ZERO, DVec3::new(0.0, 1.0, -1.0), DVec3::ZERO);
    let start = shot.velocity;
    shot.advance(&vacuum, 10.0);
    let exact = start * 10.0 + DVec3::NEG_Y * 0.5 * vacuum.gravity * 100.0;
    assert!(shot.position.distance(exact) < 1e-6);
}

/// El resultado no depende de cada cuánto se actualice el juego.
#[test]
fn result_does_not_depend_on_the_tick() {
    let fly = |ticks: usize| {
        let mut shot = Shot::fire(&round("Pzgr. 39"), DVec3::ZERO, DVec3::new(0.0, 0.03, -1.0), DVec3::ZERO);
        for _ in 0..ticks {
            shot.advance(&Environment::default(), 3.0 / ticks as f64);
        }
        shot.position
    };
    let fine = fly(30_000);
    for ticks in [90, 180, 360, 720] {
        let error = fly(ticks).distance(fine);
        println!("{ticks} pasos: {:.2} mm", error * 1000.0);
        assert!(error < 0.005);
    }
    assert_eq!(fly(360), fly(360));
}

/// La tabla de tiro lleva el proyectil al blanco, también entre fila y fila.
#[test]
fn firing_table_hits_the_target() {
    let environment = Environment::default();
    for weapon in [Weapon::kwk_30(), Weapon::mg_34()] {
        for round in &weapon.rounds {
            let table = FiringTable::new(round, &environment, 1200.0);
            for range in [40.0, 210.0, 487.0, 800.0, 1133.0] {
                let solution = table.at(range).expect("fuera de tabla");
                let (sin, cos) = solution.elevation.sin_cos();
                let shot = Shot::fire(round, DVec3::ZERO, DVec3::new(0.0, sin, -cos), DVec3::ZERO);
                let miss = shot.at_range(&environment, range).unwrap().position.y;
                assert!(miss.abs() < 0.02, "{} a {range} m: {miss} m", round.name);
            }
            assert!(table.at(-1.0).is_none() && table.at(5000.0).is_none());
        }
    }
}

#[test]
fn moving_tank_adds_its_speed() {
    let round = round("Pzgr. 39");
    let still = Shot::fire(&round, DVec3::ZERO, NORTH, DVec3::ZERO);
    let moving = Shot::fire(&round, DVec3::ZERO, NORTH, DVec3::X * 7.0);
    assert_eq!(moving.velocity - still.velocity, DVec3::X * 7.0);
    // Disparando de costado en marcha a 25 km/h, a 500 m se desvía varios metros.
    let drift = moving.at_range(&Environment::default(), 500.0).unwrap().position.x;
    println!("de costado a 25 km/h: {drift:.1} m a 500 m");
    assert!((3.0..6.0).contains(&drift));
}

#[test]
fn scatter_has_the_requested_size() {
    let direction = DVec3::new(0.3, 0.2, -1.0).normalize();
    let deviated = scatter(direction, 0.5, [1.0, 0.0]);
    assert!((deviated.angle_between(direction) * 1000.0 - 0.5).abs() < 1e-3);
    assert_eq!(scatter(direction, 0.5, [0.0, 0.0]), direction);
}

#[test]
fn ammunition_data_is_complete() {
    let cannon = Weapon::kwk_30();
    assert_eq!(
        cannon.rounds.iter().map(|round| round.kind).collect::<Vec<_>>(),
        [Kind::Solid, Kind::TungstenCore, Kind::Explosive]
    );
    assert_eq!(cannon.rounds.iter().map(|round| round.magazines * cannon.magazine).sum::<u32>(), 180);
    let gun = Weapon::mg_34();
    assert_eq!(gun.rounds[0].magazines * gun.magazine, 2250);
    assert_eq!(drag_coefficient(0.0), 0.2629);
    assert_eq!(drag_coefficient(9.0), 0.4988);
}

/// La flecha del Abrams pierde lo que dice su fuente: 69 m/s en los primeros 1.000 m y 135 m/s en 2.000 m.
#[test]
fn a_dart_keeps_its_speed() {
    let round = Weapon::m256_120mm().round("M829A1").expect("munición").clone();
    let environment = Environment::default();
    let lost = |range| round.muzzle_velocity - fire(&round, &environment, range).velocity.length();
    println!("pierde {:.0} m/s a 1.000 m y {:.0} m/s a 2.000 m", lost(1000.0), lost(2000.0));
    assert!((lost(1000.0) - 69.0).abs() < 4.0 && (lost(2000.0) - 135.0).abs() < 6.0);
    let table = FiringTable::new(&round, &environment, Weapon::m256_120mm().table_range);
    assert!(table.max_range() >= 4000.0 && table.at(2000.0).unwrap().elevation.to_degrees() < 0.35);
}

/// El 88 del Tiger pierde perforación con la distancia igual que en las tablas de la época, a menos de 2 mm.
#[test]
fn the_88_keeps_its_published_penetration() {
    let gun = Weapon::kwk_36();
    let environment = Environment::default();
    for round in gun.rounds.iter().filter(|round| !round.penetration.is_empty()) {
        let speed = |range| fire(round, &environment, range).velocity.length();
        let (near, thick) = round.penetration[0];
        for &(range, published) in &round.penetration {
            let predicted = thick * (speed(range) / speed(near)).powf(1.43);
            println!("{} a {range} m: {predicted:.0} mm, publicados {published}", round.name);
            assert!((predicted - published).abs() < 2.0);
        }
        // La mira llega a 4.000 m.
        assert!(FiringTable::new(round, &environment, gun.table_range).max_range() >= 4000.0);
    }
    assert_eq!(gun.rounds.iter().map(|round| round.magazines).sum::<u32>(), 92);
}
