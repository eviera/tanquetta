//! El comandante en un campo plano, con el mismo código del juego.

use super::*;
use crate::{ai::tests::Field, damage::faults::Fault};

#[derive(Resource, Default)]
struct Heard(Vec<Option<Call>>);

fn field(own: Model, talk: Talk) -> Field {
    Field::with(own, 5, |app| {
        app.add_plugins(LookoutPlugin)
            .insert_resource(talk)
            .init_resource::<Heard>()
            .add_systems(PostUpdate, |mut said: MessageReader<Said>, mut heard: ResMut<Heard>| {
                heard.0.extend(said.read().map(|said| said.call))
            });
    })
}

/// Lo que gritó desde la última vez.
fn heard(field: &mut Field) -> Vec<Option<Call>> {
    std::mem::take(&mut field.app.world_mut().resource_mut::<Heard>().0)
}

fn ask(field: &mut Field, seconds: f64) -> Vec<Option<Call>> {
    field.app.world_mut().write_message(AskCommander);
    field.run(seconds);
    heard(field)
}

/// Un Sherman que no pelea, a esos metros hacia el este y el norte.
fn sherman(field: &mut Field, x: f32, north: f32) -> Entity {
    field.enemy(Model::Sherman, Skill::NoThreat, x, north, 90.0)
}

/// Tanque, cantidad, hora y metros de un grito.
fn told(call: Option<Call>) -> (Option<Model>, usize, u32, u32) {
    match call {
        Some(Call::Tanks { model, count, hour, distance: Distance::Meters(meters) }) => (model, count, hour, meters),
        other => panic!("{other:?}"),
    }
}

const SHERMAN: Option<Model> = Some(Model::Sherman);

#[test]
fn each_tank_is_called_out_once() {
    let mut field = field(Model::Tiger, Talk::Always);
    sherman(&mut field, 0.0, 400.0);
    field.run(8.0);
    let calls = heard(&mut field);
    assert_eq!(calls.len(), 1, "{calls:?}");
    let (model, count, hour, meters) = told(calls[0]);
    assert_eq!((model, count, hour), (SHERMAN, 1, 12));
    assert!((300..=500).contains(&meters), "{meters}");
    // No lo repite, y al que aparece después sí lo canta: está a la derecha.
    sherman(&mut field, 300.0, 0.0);
    field.run(12.0);
    let calls = heard(&mut field);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(told(calls[0]).2, 3);
}

/// Señala una sola vez el lugar de lo que acaba de cantar, y al rato ya no.
#[test]
fn it_points_at_what_it_has_just_called() {
    let mut field = field(Model::Tiger, Talk::Asked);
    let at = Vec3::new(150.0, 1.3, -300.0);
    sherman(&mut field, at.x, -at.z);
    field.run(4.0);
    let pointing = |field: &mut Field| field.app.world_mut().resource_mut::<Commander>().pointing(Vec3::ZERO);
    assert_eq!(pointing(&mut field), None);
    assert_eq!(ask(&mut field, 2.0).len(), 1);
    let place = pointing(&mut field).expect("acaba de cantarlo");
    assert!(place.distance(at) < 2.0, "{place}");
    assert_eq!(pointing(&mut field), None);
    ask(&mut field, POINTING as f64 + 3.0);
    assert_eq!(pointing(&mut field), None);
}

#[test]
fn tanks_that_are_together_are_called_out_together() {
    let mut field = field(Model::Tiger, Talk::Always);
    for x in [-20.0, 0.0, 20.0] {
        sherman(&mut field, x, 300.0);
    }
    field.run(9.0);
    let counts: Vec<_> = heard(&mut field).into_iter().map(|call| told(call).1).collect();
    assert_eq!(counts, [3]);
    field.enemy(Model::PanzerII, Skill::NoThreat, 10.0, 310.0, 0.0);
    field.run(6.0);
    heard(&mut field);
    // Al preguntarle apuntando a otro lado, cuenta a todos: son de dos clases.
    let player = field.player;
    field.app.world_mut().get_mut::<Turret>(player).unwrap().target = Some(Vec3::new(0.0, 2.0, 900.0));
    let calls = ask(&mut field, 5.0);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!((told(calls[0]).0, told(calls[0]).1), (None, 4));
}

/// Lo que está detrás de algo no lo sabe, ni aunque se lo pregunten.
#[test]
fn it_does_not_know_what_it_cannot_see() {
    let mut field = field(Model::Tiger, Talk::Always);
    field.block(Vec3::new(0.0, 5.0, -200.0), Vec3::new(120.0, 10.0, 4.0));
    sherman(&mut field, 0.0, 400.0);
    field.run(8.0);
    assert!(heard(&mut field).is_empty());
    assert_eq!(ask(&mut field, 3.0), [Some(Call::Nothing)]);
}

#[test]
fn it_only_speaks_when_allowed() {
    for (talk, answers) in [(Talk::Asked, 1), (Talk::Never, 0)] {
        let mut field = field(Model::Tiger, talk);
        sherman(&mut field, 0.0, 300.0);
        field.run(8.0);
        assert!(heard(&mut field).is_empty());
        assert_eq!(ask(&mut field, 4.0).len(), answers, "{talk:?}");
    }
}

/// Contesta sobre el tanque al que se le apunta; si no, primero el que puede hacer daño.
#[test]
fn the_answer_starts_with_what_matters() {
    let mut field = field(Model::Tiger, Talk::Asked);
    // El Panzer II está mucho más cerca, pero no le puede hacer nada a un Tiger.
    field.enemy(Model::PanzerII, Skill::NoThreat, 150.0, 90.0, 0.0);
    field.enemy(Model::Abrams, Skill::NoThreat, -500.0, 0.0, 0.0);
    let player = field.player;
    let aim = |field: &mut Field, at: Vec3| field.app.world_mut().get_mut::<Turret>(player).unwrap().target = Some(at);
    aim(&mut field, Vec3::new(0.0, 2.0, 900.0));
    field.run(1.0);
    let order: Vec<_> = ask(&mut field, 9.0).into_iter().map(|call| (told(call).0, told(call).2)).collect();
    assert_eq!(order, [(Some(Model::Abrams), 9), (Some(Model::PanzerII), 2)]);
    aim(&mut field, Vec3::new(300.0, 2.0, -180.0));
    let calls = ask(&mut field, 5.0);
    assert_eq!(calls.len(), 1);
    assert_eq!(told(calls[0]).0, Some(Model::PanzerII));
}

/// Avisa de dónde les tiran si no veía a nadie, y se calla si lo hieren.
#[test]
fn it_warns_of_a_hidden_gun_and_falls_silent_when_wounded() {
    let mut field = field(Model::Tiger, Talk::Always);
    let hidden = sherman(&mut field, 0.0, 2600.0);
    field.run(2.5);
    let player = field.player;
    let hit = |field: &mut Field| {
        field.app.world_mut().write_message(Impact {
            shooter: hidden,
            point: Vec3::new(8.0, 0.0, 0.0),
            normal: Vec3::Y,
            velocity: Vec3::new(-500.0, -10.0, 0.0),
            surface: crate::weapons::Surface::Sand,
            caliber: 0.075,
            energy: 1e6,
            explosive: 0.0,
            ricochet: None,
            part: None,
            target: None,
            report: None,
            travelled: 2600.0,
            time: 5.0,
        });
        field.run(2.0);
    };
    hit(&mut field);
    assert_eq!(heard(&mut field), [Some(Call::UnderFire { hour: 3 })]);
    // No lo repite con cada tiro.
    hit(&mut field);
    assert!(heard(&mut field).is_empty());

    let mut damage = field.app.world_mut().get_mut::<Damage>(player).unwrap();
    let seat = damage.armor.components.iter().position(|part| part.name == "comandante").unwrap();
    damage.condition.health[seat] = 0.0;
    sherman(&mut field, 0.0, 300.0);
    field.run(6.0);
    assert!(heard(&mut field).is_empty());
    assert_eq!(ask(&mut field, 2.0), [None]);
}

/// La voz no cambia durante una partida, y entre una y otra se sortea.
#[test]
fn the_voice_is_drawn_for_each_game() {
    let mut commander = Commander::new(3);
    let mut drawn = Vec::new();
    for _ in 0..40 {
        commander.enlist(Entity::PLACEHOLDER, Model::Tiger);
        drawn.push(commander.voice().unwrap());
    }
    for voice in Tongue::German.voices() {
        let times = drawn.iter().filter(|&&other| other == voice).count();
        assert!((10..=30).contains(&times), "{voice:?} salió {times} veces de 40");
    }

    let mut field = field(Model::Sherman, Talk::Always);
    field.run(0.1);
    let first = field.app.world().resource::<Commander>().voice().unwrap();
    assert!(Tongue::English.voices().contains(&first));
    sherman(&mut field, 0.0, 300.0);
    field.run(10.0);
    assert_eq!(field.app.world().resource::<Commander>().voice(), Some(first));
}

#[test]
fn hours_are_those_of_a_clock_on_the_hull() {
    let hours = |heading: f32| {
        let hull = Quat::from_rotation_y(-heading.to_radians());
        [Vec3::NEG_Z, Vec3::X, Vec3::Z, Vec3::NEG_X].map(|way| hour(hull, way * 100.0))
    };
    assert_eq!(hours(0.0), [12, 3, 6, 9]);
    // Con el casco hacia el este, el norte queda a la izquierda.
    assert_eq!(hours(90.0), [9, 12, 3, 6]);
    let eleven = Quat::from_rotation_y(32.0_f32.to_radians()) * Vec3::NEG_Z;
    assert_eq!(hour(Quat::IDENTITY, eleven), 11);
}

/// El que calcula a ojo le erra más de lejos que de cerca, y siempre dice lo mismo del mismo tanque.
#[test]
fn the_guess_is_worse_from_afar() {
    let tank = Entity::PLACEHOLDER;
    let error = |meters: f32| {
        let mark = Mark { tank, model: Model::Sherman, way: Vec3::NEG_Z * meters, aims: false, pierces: false };
        let sightings = HashMap::from_iter([(tank, Sighting { slip: 1.0, ..default() })]);
        let guess = |own: &TankSpec| told(call(&[mark], &sightings, own, Quat::IDENTITY)).3;
        assert_eq!(guess(&TankSpec::of(Model::Abrams)), meters as u32, "el láser no se equivoca");
        guess(&TankSpec::of(Model::Tiger)) as f32 / meters - 1.0
    };
    assert_eq!(error(100.0), 0.0);
    assert!((0.1..0.25).contains(&error(1200.0)));
}

/// Avisa lo que se rompe en el propio tanque y cuándo vuelve a andar, una vez cada cosa.
#[test]
fn it_reports_its_own_damage() {
    let mut field = field(Model::Tiger, Talk::Always);
    field.run(2.5);
    let tank = field.player;
    let news = |field: &mut Field, fault: Fault, fixed: bool| {
        field.app.world_mut().write_message(FaultNews { tank, fault, fixed });
    };
    news(&mut field, Fault::Engine, false);
    news(&mut field, Fault::Turret, false);
    field.run(6.0);
    assert_eq!(heard(&mut field), [Some(Call::Lost(Fault::Engine)), Some(Call::Lost(Fault::Turret))]);
    // Dos arreglos a la vez se festejan una sola vez.
    news(&mut field, Fault::Engine, true);
    news(&mut field, Fault::Turret, true);
    field.run(6.0);
    assert_eq!(heard(&mut field), [Some(Call::Fixed)]);
}
