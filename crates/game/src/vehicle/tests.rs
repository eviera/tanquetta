//! Pruebas de manejo sin ventana: el mismo motor de físicas del juego sobre pistas simples.

use std::{sync::Arc, time::Duration};

use avian3d::prelude::*;
use bevy::{prelude::*, time::TimeUpdateStrategy};

use super::{Driver, Fitness, VehiclePlugin, VehicleState, spawn_body, spec::TankSpec};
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
        Self::with(TankSpec::panzer_ii(), slope)
    }

    fn with(spec: TankSpec, slope: f32) -> Self {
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
        let tank = spawn_body(&mut commands, Arc::new(spec), start, 0.0);
        app.world_mut().flush();
        let mut track = Self { app, tank };
        track.drive(0.0, 0.0, 2.0);
        track
    }

    fn drive(&mut self, throttle: f32, steer: f32, seconds: f32) {
        *self.app.world_mut().get_mut::<Driver>(self.tank).unwrap() = Driver { throttle, steer };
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
    assert!((-3.5..-1.0).contains(&lowest), "tiene que cabecear un poco, no de más: {lowest}");
    let ideal = (speed / 3.6).powi(2) / (2.0 * 0.72 * 9.81);
    assert!(distance > ideal * 0.8 && distance < ideal * 2.5, "{distance} contra {ideal}");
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
    let terrain = Terrain::default();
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
            *app.world_mut().get_mut::<Driver>(tank).unwrap() = Driver { throttle: 1.0, steer };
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

/// Medidas de suavidad mientras se maneja con un stick de pulso humano: nunca derecho ni a fondo.
#[derive(Default, Debug)]
struct Ride {
    /// Velocidad de cabeceo y de rolido, en grados por segundo (media cuadrática).
    pitch_rate: f32,
    roll_rate: f32,
    /// Veces por segundo que el tanque pasa de acelerar a frenar o al revés.
    surges: f32,
    /// Cambio de la velocidad de giro, en grados/s² (media cuadrática).
    yaw_jerk: f32,
    slowest: f32,
    fastest: f32,
}

fn ride(app: &mut App, tank: Entity, stick: Vec2, seconds: f32) -> Ride {
    let mut ride = Ride { slowest: f32::MAX, ..default() };
    let mut thumb = crate::controls::Thumb::default();
    let steps = (seconds as f64 * TICK_RATE) as usize;
    let (mut velocity, mut slow, mut sign, mut yaw_before) = (None::<f32>, 0.0f32, 0.0f32, None::<f32>);
    for i in 0..steps {
        let t = i as f32 / TICK_RATE as f32;
        // Temblor rápido y deriva lenta del pulgar.
        let wobble =
            Vec2::new(0.07 * (t * 2.1).sin() + 0.03 * (t * 13.0).sin(), 0.05 * (t * 1.3).cos() + 0.02 * (t * 17.0).sin());
        let input = if stick == Vec2::ZERO {
            Vec2::ZERO
        } else {
            thumb.steady(crate::controls::drive_stick((stick + wobble).clamp_length_max(1.0)))
        };
        *app.world_mut().get_mut::<Driver>(tank).unwrap() = Driver { throttle: input.y, steer: input.x };
        app.update();
        let rotation = app.world().get::<Rotation>(tank).unwrap().0;
        let spin = rotation.inverse() * app.world().get::<AngularVelocity>(tank).unwrap().0 * 57.3;
        let speed = (rotation.inverse() * app.world().get::<LinearVelocity>(tank).unwrap().0).z * -3.6;
        ride.pitch_rate += spin.x * spin.x;
        ride.roll_rate += spin.z * spin.z;
        ride.yaw_jerk += ((spin.y - yaw_before.unwrap_or(spin.y)) * TICK_RATE as f32).powi(2);
        yaw_before = Some(spin.y);
        ride.slowest = ride.slowest.min(speed);
        ride.fastest = ride.fastest.max(speed);
        let acceleration = (speed - velocity.unwrap_or(speed)) / 3.6 * TICK_RATE as f32;
        velocity = Some(speed);
        slow += (acceleration - slow) * 0.08;
        if slow.abs() > 0.3 && slow.signum() != sign {
            ride.surges += if sign == 0.0 { 0.0 } else { 1.0 };
            sign = slow.signum();
        }
    }
    let n = steps as f32;
    ride.pitch_rate = (ride.pitch_rate / n).sqrt();
    ride.roll_rate = (ride.roll_rate / n).sqrt();
    ride.yaw_jerk = (ride.yaw_jerk / n).sqrt();
    ride.surges /= seconds;
    ride
}

/// (nombre, stick, segundos), en el orden en que se manejan.
const STICK_ROUTE: [(&str, Vec2, f32); 9] = [
    ("arranque", Vec2::new(0.0, 0.8), 6.0),
    ("derecho", Vec2::new(0.0, 0.8), 10.0),
    ("curva suave", Vec2::new(0.35, 0.8), 6.0),
    ("curva cerrada", Vec2::new(-0.7, 0.65), 6.0),
    ("derecho otra vez", Vec2::new(0.0, 0.9), 6.0),
    ("a media palanca", Vec2::new(0.0, 0.5), 6.0),
    ("soltar", Vec2::ZERO, 5.0),
    ("girar parado", Vec2::new(0.9, 0.0), 5.0),
    ("marcha atrás", Vec2::new(0.0, -0.8), 5.0),
];

#[test]
fn stick_ride_on_flat_ground() {
    flat_ride(TankSpec::panzer_ii());
}

#[test]
fn stick_ride_on_flat_ground_in_a_sherman() {
    flat_ride(TankSpec::sherman());
}

fn flat_ride(spec: TankSpec) {
    let mut track = Track::with(spec, 0.0);
    for (name, stick, seconds) in STICK_ROUTE {
        let ride = ride(&mut track.app, track.tank, stick, seconds);
        println!("plano {name:>16}: {ride:.1?} rumbo {:.0}", track.heading());
        assert!(ride.surges <= 0.35, "{name}: da tirones");
        assert!(ride.pitch_rate < 2.5, "{name}: cabecea demasiado");
    }
}

#[test]
fn stick_ride_on_the_real_map() {
    map_ride(TankSpec::panzer_ii());
}

#[test]
fn stick_ride_on_the_real_map_in_a_sherman() {
    map_ride(TankSpec::sherman());
}

fn map_ride(spec: TankSpec) {
    use crate::terrain::Terrain;
    let mut app = headless();
    app.insert_resource(Terrain::default()).add_plugins(crate::physics::GroundPlugin);
    app.finish();
    app.cleanup();
    app.update();
    let place = app.world().resource::<Terrain>().resting_transform(0.0, 0.0, 14f32.to_radians(), 1.4);
    let tank = spawn_body(&mut app.world_mut().commands(), Arc::new(spec), place, 0.0);
    app.world_mut().flush();
    ride(&mut app, tank, Vec2::ZERO, 2.0);
    for (name, stick, seconds) in STICK_ROUTE {
        let ride = ride(&mut app, tank, stick, seconds);
        println!("mapa {name:>16}: {ride:.1?}");
        // Lo que cabecearía un tanque rígido apoyado en el terreno a esa velocidad.
        let (position, rotation) = (app.world().get::<Position>(tank).unwrap().0, app.world().get::<Rotation>(tank).unwrap().0);
        let ahead = (rotation * Vec3::NEG_Z).with_y(0.0).normalize();
        let terrain = app.world().resource::<Terrain>();
        let slope = |d: f32, reach: f32| {
            let h = |d: f32| terrain.height(position.x + ahead.x * d, position.z + ahead.z * d);
            ((h(d + reach) - h(d - reach)) / (2.0 * reach)).atan().to_degrees()
        };
        let rate = |reach: f32| {
            let changes = (0..200).map(|i| (slope(i as f32 * 0.5 + 0.5, reach) - slope(i as f32 * 0.5, reach)).powi(2) * 4.0);
            (changes.sum::<f32>() / 200.0).sqrt() * ride.fastest / 3.6
        };
        println!("     terreno a esa velocidad: {:.1} °/s (tramos de 2,5 m), {:.1} °/s (8 m)", rate(1.25), rate(4.0));
    }
}

/// Lo que se ve avanza parejo aunque los cuadros no coincidan con los pasos de la simulación.
#[test]
fn drawn_motion_is_even_between_frames() {
    let mut track = Track::new(0.0);
    track.drive(1.0, 0.0, 12.0);
    let frame = 1.0 / 73.0;
    track.app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(frame)));
    let drawn = |track: &Track| track.app.world().get::<Transform>(track.tank).unwrap().translation.z;
    for _ in 0..5 {
        track.app.update();
    }
    let mut before = drawn(&track);
    let speeds: Vec<f32> = (0..60)
        .map(|_| {
            track.app.update();
            let now = drawn(&track);
            let speed = (before - now) / frame as f32;
            before = now;
            speed
        })
        .collect();
    let (low, high) = speeds.iter().fold((f32::MAX, f32::MIN), |(low, high), &v| (low.min(v), high.max(v)));
    println!("velocidad dibujada entre {low:.2} y {high:.2} m/s");
    assert!(high - low < 0.05 * high, "avanza a saltos");
}

/// El Sherman llega a su velocidad, frena, sube lo que sube uno real y no trepa lo imposible.
#[test]
fn a_sherman_drives_like_thirty_tonnes() {
    let mut track = Track::with(TankSpec::sherman(), 0.0);
    track.drive(1.0, 0.0, 4.0);
    let early = track.speed();
    track.drive(1.0, 0.0, 12.0);
    let fast = track.speed();
    println!("Sherman: {early:.1} km/h a los 4 s y {fast:.1} a los 16 s");
    assert!((22.0..27.0).contains(&fast) && early < 0.8 * fast);
    let start = track.position().z;
    track.drive(-1.0, 0.0, 3.0);
    println!("frena en {:.1} m", (track.position().z - start).abs());
    assert!(track.speed() < 1.0);
    for (slope, climbs) in [(15.0, true), (40.0, false)] {
        let mut track = Track::with(TankSpec::sherman(), slope);
        track.drive(1.0, 0.0, 10.0);
        println!("cuesta de {slope}°: {:.1} km/h", track.speed());
        assert_eq!(track.speed() > 3.0, climbs, "cuesta de {slope}°");
    }
}

/// El Abrams acelera como dice su ficha y gira en el lugar, con una oruga para cada lado.
#[test]
fn an_abrams_is_fast_and_turns_on_the_spot() {
    let mut track = Track::with(TankSpec::m1a2(), 0.0);
    let start = track.position();
    track.drive(0.0, 1.0, 3.0);
    let [left, right] = [0, 1].map(|side| track.state().tracks[side].speed);
    let moved = (track.position() - start).with_y(0.0).length();
    println!("giro en el lugar: rumbo {:.0}°, se corrió {moved:.2} m, orugas a {left:.1} y {right:.1} m/s", track.heading());
    assert!(track.heading() > 60.0 && moved < 0.8 && left > 0.4 && right < -0.4);

    let mut track = Track::with(TankSpec::m1a2(), 0.0);
    let mut time = 0.0;
    while track.speed() < 32.0 && time < 20.0 {
        track.drive(1.0, 0.0, 0.1);
        time += 0.1;
    }
    track.drive(1.0, 0.0, 14.0);
    println!("Abrams: 32 km/h en {time:.1} s y {:.1} km/h de máxima", track.speed());
    assert!((5.5..8.5).contains(&time) && (44.0..50.0).contains(&track.speed()));
    let mut track = Track::with(TankSpec::m1a2(), 25.0);
    track.drive(1.0, 0.0, 10.0);
    assert!(track.speed() > 3.0, "no sube 25°");
}

#[test]
fn stick_ride_on_flat_ground_in_an_abrams() {
    flat_ride(TankSpec::m1a2());
}

#[test]
fn stick_ride_on_the_real_map_in_an_abrams() {
    map_ride(TankSpec::m1a2());
}

/// El Tiger es lento para arrancar, pero pesa seis Panzer II: llega a su velocidad, sube y gira en el lugar.
#[test]
fn the_tiger_moves_its_57_tonnes() {
    let mut track = Track::with(TankSpec::tiger(), 0.0);
    let start = track.position();
    track.drive(0.0, 1.0, 4.0);
    let moved = (track.position() - start).with_y(0.0).length();
    println!("giro en el lugar: rumbo {:.0}°, se corrió {moved:.2} m", track.heading());
    assert!(track.heading() > 45.0 && moved < 0.8);

    let mut track = Track::with(TankSpec::tiger(), 0.0);
    let mut time = 0.0;
    while track.speed() < 20.0 && time < 30.0 {
        track.drive(1.0, 0.0, 0.1);
        time += 0.1;
    }
    track.drive(1.0, 0.0, 8.0);
    println!("Tiger: 20 km/h en {time:.1} s y {:.1} km/h de máxima", track.speed());
    assert!((5.0..12.0).contains(&time) && (22.0..26.0).contains(&track.speed()));
    let mut track = Track::with(TankSpec::tiger(), 25.0);
    track.drive(1.0, 0.0, 10.0);
    assert!(track.speed() > 3.0, "no sube 25°: {:.1} km/h", track.speed());
}

#[test]
fn stick_ride_on_flat_ground_with_a_tiger() {
    flat_ride(TankSpec::tiger());
}

#[test]
fn stick_ride_over_the_real_map_with_a_tiger() {
    map_ride(TankSpec::tiger());
}

/// Lo que se avanza y se gira en `seconds` con unas averías.
fn crippled(spec: TankSpec, fitness: Fitness, (throttle, steer): (f32, f32), seconds: f32) -> (f32, f32) {
    let mut track = Track::with(spec, 0.0);
    track.app.world_mut().entity_mut(track.tank).insert(fitness);
    let (start, heading) = (track.position(), track.heading());
    track.drive(throttle, steer, seconds);
    let turned = (track.heading() - heading + 540.0).rem_euclid(360.0) - 180.0;
    (track.position().distance(start), turned)
}

/// Con una oruga cortada el tanque gira alrededor de ella, para el lado que se le pide, y no se va a ningún lado.
#[test]
fn a_broken_track_leaves_the_tank_turning_in_place() {
    for spec in [TankSpec::panzer_ii, TankSpec::tiger, TankSpec::sherman, TankSpec::m1a2] {
        for (tracks, forward) in [([false, true], -1.0), ([true, false], 1.0)] {
            let broken = Fitness { tracks, ..default() };
            // Hacia adelante gira para el lado de la oruga cortada.
            let (gone, turned) = crippled(spec(), broken, (1.0, 0.0), 3.0);
            println!("{}: {tracks:?} adelante: {gone:.1} m, {turned:.0}°", spec().name);
            assert!(gone < 4.0 && turned * forward > 12.0 && turned.abs() < 150.0);
            for steer in [-1.0, 1.0] {
                let (gone, turned) = crippled(spec(), broken, (0.0, steer), 3.0);
                println!("   doblando {steer}: {gone:.1} m, {turned:.0}°");
                assert!(gone < 4.0 && turned * steer > 12.0);
            }
        }
        let (gone, turned) = crippled(spec(), Fitness { tracks: [false; 2], ..default() }, (1.0, 1.0), 3.0);
        assert!(gone < 0.1 && turned.abs() < 1.0, "con las dos cortadas se movió {gone} m y {turned}°");
    }
}

/// Sin motor no arranca, pero andando frena; con el motor dañado anda, más despacio.
#[test]
fn a_dead_engine_stops_the_tank_and_a_damaged_one_slows_it() {
    let dead = Fitness { engine: false, power: 0.0, ..default() };
    let (gone, turned) = crippled(TankSpec::tiger(), dead, (1.0, 1.0), 4.0);
    assert!(gone < 0.1 && turned.abs() < 0.5, "sin motor se movió {gone} m y {turned}°");

    let top = |fitness: Fitness| {
        let mut track = Track::with(TankSpec::tiger(), 0.0);
        track.app.world_mut().entity_mut(track.tank).insert(fitness);
        track.drive(1.0, 0.0, 15.0);
        (track.speed(), track)
    };
    let ((well, mut track), (hurt, _)) = (top(Fitness::default()), top(Fitness { power: 0.5, ..default() }));
    println!("Tiger: sano {well:.0} km/h, con medio motor {hurt:.0} km/h");
    assert!(hurt > 0.4 * well && hurt < 0.8 * well);
    // Se rompe en plena marcha: rueda un poco, y la marcha atrás lo frena.
    track.app.world_mut().entity_mut(track.tank).insert(dead);
    let start = track.position();
    track.drive(-1.0, 0.0, 5.0);
    assert!(track.speed().abs() < 0.5 && track.position().distance(start) < 25.0, "sigue a {} km/h", track.speed());
}
