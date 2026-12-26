//! Pruebas de manejo sin ventana: el mismo motor de físicas del juego sobre pistas simples.

use std::{sync::Arc, time::Duration};

use avian3d::prelude::*;
use bevy::{prelude::*, time::TimeUpdateStrategy};

use super::{Driver, VehiclePlugin, VehicleState, spawn_body, spec::TankSpec};
use crate::physics::{PhysicsCorePlugin, TICK_RATE, ground_layers};

fn headless() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsCorePlugin,
        VehiclePlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / TICK_RATE)));
    app
}

struct Track {
    app: App,
    tank: Entity,
}

impl Track {
    /// Pista inclinada `slope` grados: hacia −Z sube.
    fn new(slope: f32) -> Self {
        let mut app = headless();
        let tilt = Quat::from_rotation_x(slope.to_radians());
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(400.0, 2.0, 800.0),
            Transform::from_translation(tilt * Vec3::NEG_Y).with_rotation(tilt),
            ground_layers(),
            Friction::new(0.6),
        ));
        app.finish();
        app.cleanup();
        app.update();
        let mut commands = app.world_mut().commands();
        let start = Transform::from_translation(tilt * Vec3::Y * 0.05).with_rotation(tilt);
        let tank = spawn_body(&mut commands, Arc::new(TankSpec::panzer_ii()), start, 0.0);
        app.world_mut().flush();
        let mut track = Self { app, tank };
        track.drive(0.0, 0.0, 2.0);
        track
    }

    fn drive(&mut self, throttle: f32, steer: f32, seconds: f32) {
        *self.app.world_mut().get_mut::<Driver>(self.tank).unwrap() = Driver { throttle, steer, brake: 0.0 };
        for _ in 0..(seconds as f64 * TICK_RATE) as usize {
            self.app.update();
        }
    }

    fn position(&self) -> Vec3 {
        self.app.world().get::<Position>(self.tank).unwrap().0
    }

    fn rotation(&self) -> Quat {
        self.app.world().get::<Rotation>(self.tank).unwrap().0
    }

    /// Velocidad hacia adelante en km/h.
    fn speed(&self) -> f32 {
        self.state().motion.speed * 3.6
    }

    fn state(&self) -> &VehicleState {
        self.app.world().get::<VehicleState>(self.tank).unwrap()
    }

    /// Cabeceo (positivo, trompa arriba) y rolido (positivo, inclinado a la derecha) respecto del horizonte, en grados.
    fn attitude(&self) -> (f32, f32) {
        let rotation = self.rotation();
        ((rotation * Vec3::NEG_Z).y.asin().to_degrees(), -(rotation * Vec3::X).y.asin().to_degrees())
    }

    fn heading(&self) -> f32 {
        let ahead = self.rotation() * Vec3::NEG_Z;
        ahead.x.atan2(-ahead.z).to_degrees()
    }
}

#[test]
fn rests_level_and_still() {
    let mut track = Track::new(0.0);
    let start = track.position();
    track.drive(0.0, 0.0, 5.0);
    println!("reposo {start:?} -> {:?} {:?}", track.position(), track.attitude());
    assert!(track.position().distance(start) < 0.005);
    assert!(start.y.abs() < 0.03, "altura {}", start.y);
    let (pitch, roll) = track.attitude();
    assert!(pitch.abs() < 1.0 && roll.abs() < 0.2);
}

#[test]
fn accelerates_through_the_gears_and_coasts() {
    let mut track = Track::new(0.0);
    let mut log = String::new();
    for second in 1..=25 {
        track.drive(1.0, 0.0, 1.0);
        let state = track.state();
        log += &format!(
            "{second}s {:.1} km/h m{} {:.0} rpm cab {:.1}\n",
            track.speed(),
            state.drivetrain.gear,
            state.drivetrain.rpm,
            track.attitude().0
        );
    }
    println!("{log}");
    let top = track.speed();
    assert!((25.0..41.0).contains(&top), "máxima {top}");
    assert!(track.heading().abs() < 2.0, "se desvió {}", track.heading());
    track.drive(0.0, 0.0, 2.0);
    let coasting = track.speed();
    println!("rodadura 2 s: {coasting}");
    assert!(coasting < top - 3.0 && coasting > 2.0);
}

#[test]
fn braking_dips_the_nose_and_stops() {
    let mut track = Track::new(0.0);
    track.drive(1.0, 0.0, 15.0);
    let (start, speed, level) = (track.position(), track.speed(), track.attitude().0);
    let mut lowest = 0.0f32;
    let mut seconds = 0.0;
    while track.speed() > 1.0 && seconds < 10.0 {
        track.drive(-1.0, 0.0, 0.05);
        lowest = lowest.min(track.attitude().0 - level);
        seconds += 0.05;
    }
    let distance = track.position().distance(start);
    println!("frenada desde {speed:.1} km/h: {distance:.1} m, {seconds:.2} s, cabeceo {lowest:.2}°");
    assert!(lowest < -1.0, "no cabeceó: {lowest}");
    let ideal = (speed / 3.6).powi(2) / (2.0 * 0.72 * 9.81);
    assert!(distance > ideal * 0.8 && distance < ideal * 2.0, "{distance} contra {ideal}");
}

#[test]
fn reverses() {
    let mut track = Track::new(0.0);
    track.drive(-1.0, 0.0, 5.0);
    println!("reversa {:.1} km/h", track.speed());
    assert!((-7.0..-4.0).contains(&track.speed()));
}

#[test]
fn turns_and_leans_outward() {
    let mut track = Track::new(0.0);
    track.drive(1.0, 0.0, 10.0);
    let mut lean = 0.0f32;
    for i in 0..30 {
        let before = track.heading();
        track.drive(1.0, 1.0, 0.1);
        lean = lean.min(track.attitude().1);
        if i % 5 == 0 {
            println!(
                "{:.1} km/h giro {:.1}°/s rolido {:.2}",
                track.speed(),
                super::turret::angle_difference(track.heading().to_radians(), before.to_radians()).to_degrees() / 0.1,
                track.attitude().1
            );
        }
    }
    println!("rumbo {:.0}, rolido máximo {lean:.2}", track.heading());
    assert!(track.heading().abs() > 20.0);
    // Doblando a la derecha, el casco se inclina hacia la izquierda.
    assert!(lean < -0.7, "no se inclinó: {lean}");
}

#[test]
fn pivots_from_standstill_both_ways() {
    for steer in [-1.0, 1.0] {
        let mut track = Track::new(0.0);
        track.drive(0.0, steer, 3.0);
        println!("giro parado {steer}: rumbo {:.1}, pos {:?}", track.heading(), track.position());
        assert!(track.heading() * steer > 30.0);
        assert!(track.position().length() < 6.0);
    }
}

/// Metros que avanza cuesta arriba en 12 segundos a fondo.
fn climb(slope: f32) -> f32 {
    let mut track = Track::new(slope);
    let start = track.position();
    track.drive(1.0, 0.0, 12.0);
    let gained = (track.position().y - start.y) / slope.to_radians().sin();
    println!("cuesta de {slope}°: {gained:.1} m, {:.1} km/h, marcha {}", track.speed(), track.state().drivetrain.gear);
    gained
}

#[test]
fn climbs_moderate_slopes_but_not_steep_ones() {
    assert!(climb(15.0) > 13.0);
    assert!(climb(25.0) > 10.0);
    assert!(climb(38.0) < 1.0);
    assert!(climb(45.0) < 1.0);
}

#[test]
fn holds_on_a_slope_with_the_brake() {
    let mut track = Track::new(20.0);
    let start = track.position();
    track.drive(0.0, 0.0, 10.0);
    println!("corrimiento en 20°: {:.4}", track.position().distance(start));
    assert!(track.position().distance(start) < 0.02);
}

#[test]
fn does_not_go_through_walls() {
    let mut track = Track::new(0.0);
    track.app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(20.0, 6.0, 1.0),
        Transform::from_xyz(0.0, 3.0, -40.0),
        ground_layers(),
    ));
    track.drive(1.0, 0.0, 14.0);
    println!("contra la pared: {:?} {:?} {:.1} km/h", track.position(), track.attitude(), track.speed());
    assert!(track.position().z > -39.5 + 2.2, "la atravesó");
    assert!(track.speed().abs() < 2.0);
    assert!(track.attitude().0 < 35.0);
}

#[test]
fn a_parked_sherman_stops_it() {
    let mut track = Track::new(0.0);
    let mut commands = track.app.world_mut().commands();
    let sherman = spawn_body(&mut commands, Arc::new(TankSpec::sherman()), Transform::from_xyz(0.0, 0.02, -45.0), 0.0);
    track.app.world_mut().flush();
    track.drive(1.0, 0.0, 6.0);
    let before = track.speed();
    track.drive(1.0, 0.0, 10.0);
    let pushed = track.app.world().get::<Position>(sherman).unwrap().0;
    println!("choque a ~{before:.0} km/h: panzer {:?}, sherman {pushed:?}", track.position());
    assert!(track.position().z - pushed.z > 4.8, "se superponen");
    assert!((pushed.z + 45.0).abs() < 2.0, "el Sherman se corrió demasiado");
}

#[test]
fn drives_over_a_small_rock() {
    let mut track = Track::new(0.0);
    track.app.world_mut().spawn((
        RigidBody::Static,
        Collider::sphere(0.45),
        Transform::from_xyz(0.965, -0.2, -15.0),
        ground_layers(),
    ));
    let mut lean = 0.0f32;
    for _ in 0..120 {
        track.drive(0.6, 0.0, 0.1);
        lean = lean.min(track.attitude().1);
    }
    println!("piedra: {:?}, rolido {lean:.2}", track.position());
    assert!(track.position().z < -20.0, "quedó trabado");
    assert!(lean < -1.0, "ni se movió al pasarla");
}

#[test]
fn the_gun_barrel_is_solid() {
    let mut track = Track::new(0.0);
    // Viga a la altura del cañón: el casco pasaría por debajo.
    track.app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(20.0, 0.3, 0.6),
        Transform::from_xyz(0.0, 1.62, -20.0),
        ground_layers(),
    ));
    track.drive(0.5, 0.0, 12.0);
    let gap = track.position().z + 19.7;
    println!("cañón contra la viga: {gap:.2} m del centro del tanque, {:?}", track.attitude());
    assert!(gap > 1.6, "el cañón atravesó la viga");
}

/// Recorre el mapa del juego desde varios puntos, incluso contra las montañas.
#[test]
fn survives_the_real_map() {
    use crate::terrain::Terrain;
    let mut app = headless();
    let terrain = Terrain::generate();
    app.insert_resource(terrain).add_plugins(crate::physics::GroundPlugin);
    app.finish();
    app.cleanup();
    app.update();
    let spec = Arc::new(TankSpec::panzer_ii());
    let starts = [
        (0.0, 0.0, 14.0),
        (480.0, -380.0, -30.0),
        (520.0, -480.0, -40.0),
        (-300.0, -640.0, 0.0),
        (300.0, 500.0, 120.0),
        (930.0, 200.0, -90.0),
    ];
    let tanks = starts.map(|(x, z, yaw): (f32, f32, f32)| {
        let place = app.world().resource::<Terrain>().resting_transform(x, z, yaw.to_radians(), 1.4);
        let tank = spawn_body(&mut app.world_mut().commands(), spec.clone(), place, 0.0);
        app.world_mut().flush();
        tank
    });
    for second in 0..40 {
        for tank in tanks {
            // Va zigzagueando a fondo.
            let steer = if second % 9 == 4 {
                0.6
            } else if second % 9 == 8 {
                -0.6
            } else {
                0.0
            };
            *app.world_mut().get_mut::<Driver>(tank).unwrap() = Driver { throttle: 1.0, steer, brake: 0.0 };
        }
        for _ in 0..TICK_RATE as usize {
            app.update();
        }
        for (i, tank) in tanks.into_iter().enumerate() {
            let position = app.world().get::<Position>(tank).unwrap().0;
            let rotation = app.world().get::<Rotation>(tank).unwrap().0;
            let speed = app.world().get::<VehicleState>(tank).unwrap().motion.speed * 3.6;
            let ground = app.world().resource::<Terrain>().height(position.x, position.z);
            let (pitch, upright) = ((rotation * Vec3::NEG_Z).y.asin().to_degrees(), (rotation * Vec3::Y).y);
            if second % 4 == 3 {
                println!(
                    "mapa {i} {:>2}s {position:.0} {speed:.1} km/h cab {pitch:.0} sobre suelo {:.2}",
                    second + 1,
                    position.y - ground
                );
            }
            assert!(position.is_finite());
            assert!(position.y - ground > -0.6, "tanque {i} se hundió en {position}");
            assert!(position.y - ground < 3.0, "tanque {i} voló en {position}");
            assert!(upright > 0.5, "tanque {i} volcó en {position}");
        }
    }
}

/// Doblar cuesta velocidad, pero el conductor rebaja a tiempo y el tanque no se queda.
#[test]
fn keeps_moving_through_turns() {
    for (steer, run_up) in [(0.3, 10.0), (0.6, 10.0), (1.0, 10.0), (0.35, 5.0), (0.35, 0.0), (0.7, 0.0)] {
        let mut track = Track::new(0.0);
        track.drive(1.0, 0.0, run_up);
        let mut slowest = f32::MAX;
        let mut log = format!("doblando {steer}: {:.0} km/h", track.speed());
        for _ in 0..12 {
            let before = track.heading();
            track.drive(1.0, steer, 1.0);
            let turned = super::turret::angle_difference(track.heading().to_radians(), before.to_radians()).to_degrees();
            slowest = slowest.min(track.speed());
            log += &format!(" | {:.1} m{} {turned:.0}°/s", track.speed(), track.state().drivetrain.gear);
        }
        println!("{log}");
        assert!(slowest > 2.0 && track.speed() > 3.0, "se quedó doblando con {steer}");
    }
}
