//! El mapa de la demo tiene que seguir siendo el de siempre, y los generados tienen que poder jugarse.

use glam::Vec2;
use map::*;

/// Alturas medidas antes de que el terreno se pudiera cambiar.
#[test]
fn the_demo_ground_is_the_original_one() {
    let start = std::time::Instant::now();
    let ground = Ground::new(&Map::demo().land);
    println!("terreno listo en {:?}", start.elapsed());
    for (x, z, expected) in [
        (0.0, 0.0, 0.0),
        (125.0, -250.0, 2.4184074),
        (-600.0, 437.5, -2.3506851),
        (551.0, -647.0, 113.0),
        (570.0, -640.0, 107.99961),
        (640.0, -700.0, 89.62804),
        (500.0, -500.0, 28.14819),
        (-800.0, -950.0, 19.514986),
        (900.0, 900.0, 2.6046598),
        (26.0, -62.0, 1.2403952),
        (1500.0, -1800.0, 183.99788),
        (-3000.0, 4000.0, 133.79214),
    ] {
        let height = ground.shape().at(x, z);
        println!("{x} {z}: {height}, diferencia {}", height - expected);
        assert!((height - expected).abs() < 0.01, "{x} {z}: {height} en vez de {expected}");
    }
    let clearings = Map::demo().clearings();
    let counts: Vec<_> = (0..KINDS.len()).map(|kind| sow(&ground, kind, &clearings).len()).collect();
    assert_eq!(counts, [276, 1035, 6907, 67237, 33456, 2891, 0, 0, 0]);
}

/// Cualquier semilla da un mapa con llanura para pelear, arranque manejable y cimas donde entra un tanque.
#[test]
fn random_maps_are_playable() {
    let mut djebels = [0; 7];
    for seed in 1..=24 {
        let map = Map::new(seed * 7919);
        let ground = Ground::new(&map.land);
        let places = (-48..=48).flat_map(|i| (-48..=48).map(move |j| (i as f32 * 20.0, j as f32 * 20.0)));
        let slopes: Vec<f32> = places.map(|(x, z)| ground.slope(x, z, 2.5)).collect();
        let share = |limit: f32| slopes.iter().filter(|&&slope| slope < limit).count() as f32 / slopes.len() as f32;
        let start = ground.slope(0.0, 0.0, 2.5);
        println!(
            "{seed}: {:.0} % suave, {:.0} % transitable, arranque {start:.0}°, {} cerros, {} cordilleras",
            100.0 * share(13.0),
            100.0 * share(28.0),
            map.land.djebels.len(),
            map.land.ranges.len()
        );
        assert!(share(13.0) > 0.45 && share(28.0) > 0.75 && start < 20.0);
        for summit in &map.land.summits {
            assert!(ground.slope(summit.at.0, summit.at.1, 3.0) < 12.0, "cima despareja en {summit:?}");
        }
        djebels[map.land.djebels.len()] += 1;
    }
    assert!(djebels.iter().filter(|&&count| count > 0).count() >= 3, "siempre salen iguales: {djebels:?}");
}

#[test]
fn adding_a_djebel_keeps_the_others() {
    let mut land = Map::new(5).land;
    land.set_djebels(3);
    let before = land.djebels.clone();
    land.set_djebels(4);
    assert_eq!((land.djebels.len(), &land.djebels[..3]), (4, &before[..]));
}

#[test]
fn a_map_survives_being_saved() {
    let mut map = Map::new(1943);
    map.name = "Paso de «Kasserine»".into();
    let mut sherman = Unit::new(Model::Sherman, Vec2::new(120.5, -340.0), 75.0);
    sherman.motion = Motion::Patrol(80.0);
    sherman.damage = 40.0;
    sherman.skill = Skill::Elite;
    sherman.objective = false;
    sherman.set_rounds(&Model::Sherman.sheet().stowage[0], "M61", 12);
    map.sky = Sky { hour: 5.5, clouds: 35.0, moon: Moon::LastQuarter, ..map.sky };
    map.enemies = vec![sherman, Unit::new(Model::Sherman, Vec2::new(-50.0, 60.0), 0.0)];
    let folder = std::env::temp_dir().join(format!("tanquetta-{}", std::process::id()));
    let path = folder.join("kasserine.ron");
    map.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    println!("{text}");
    assert_eq!(Map::load(&path).unwrap(), map);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "quedó algún archivo a medias");
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&folder).unwrap();
    assert!(Map::load(&path).unwrap_err().0.contains("kasserine.ron"));
    assert!(Map::parse("(version: 1, name: 3)").is_err());
}

/// Un archivo escrito a mano con disparates se acomoda a lo posible.
#[test]
fn nonsense_is_brought_back_within_limits() {
    let text = r#"(version: 1, name: "x", land: (seed: 3, waves: 90), sky: (hour: -2, clouds: 400), enemies: [
        (model: Sherman, at: (90000, NaN), heading: -90, damage: 300, motion: Patrol(9999), ammo: {"M61": 500, "piedras": 3})],
        player: (model: PanzerII, at: (0, 0), heading: 0, damage: 100, motion: Patrol(50), ammo: {"Pzgr. 40": 180}))"#;
    let map = Map::parse(text).unwrap();
    let enemy = &map.enemies[0];
    assert_eq!((enemy.at, enemy.heading, enemy.damage), ((EDGE, -EDGE), 270.0, 100.0));
    assert_eq!((enemy.motion, enemy.shells(), enemy.ammo.get("piedras")), (Motion::Patrol(400.0), 90, None));
    assert_eq!(map.sky, Sky { hour: 22.0, clouds: 100.0, moon: Moon::Random, ..map.sky });
    assert_eq!((map.land.waves, map.player.damage, map.player.motion), (3.0, 90.0, Motion::Fixed));
    // Entran 180 en total: los de Pzgr. 39 ocupan su lugar primero.
    assert_eq!((map.player.rounds("Pzgr. 39"), map.player.shells()), (90, 180));
}

#[test]
fn ammunition_never_exceeds_what_fits() {
    let mut panzer = Unit::new(Model::PanzerII, Vec2::ZERO, 0.0);
    let cannon = &Model::PanzerII.sheet().stowage[0];
    assert_eq!(panzer.shells(), 180);
    panzer.set_rounds(cannon, "Pzgr. 40", 100);
    assert_eq!(panzer.rounds("Pzgr. 40"), 30, "estaba lleno");
    panzer.set_rounds(cannon, "Pzgr. 39", 45);
    panzer.set_rounds(cannon, "Pzgr. 40", 100);
    // De a cargadores enteros.
    assert_eq!((panzer.rounds("Pzgr. 39"), panzer.rounds("Pzgr. 40"), panzer.shells()), (40, 80, 180));
    panzer.set_rounds(cannon, "Pzgr. 40", 30);
    panzer.set_rounds(cannon, "Pzgr. 39", 90);
    assert!(panzer.ammo.is_empty(), "la dotación normal no se guarda");
}

/// Se puede manejar cualquier tanque, contra cualquier otro, y el archivo lo recuerda.
#[test]
fn any_tank_can_be_driven_and_any_can_be_an_enemy() {
    for own in Model::ALL {
        let mut map = Map::new(3);
        map.player.change_model(own);
        map.enemies = Model::ALL.map(|model| Unit::new(model, Vec2::new(50.0, 80.0), 0.0)).into();
        let text = ron::to_string(&map).unwrap();
        assert_eq!(Map::parse(&text).unwrap(), map);
    }
    let mut unit = Unit::new(Model::PanzerII, Vec2::ZERO, 0.0);
    unit.set_rounds(&Model::PanzerII.sheet().stowage[0], "Pzgr. 39", 20);
    unit.change_model(Model::Sherman);
    assert!(unit.ammo.is_empty() && unit.shells() == 90);
}

#[test]
fn problems_are_pointed_out() {
    let demo = Map::demo();
    assert_eq!(demo.problems(&Ground::new(&demo.land)), []);
    let mut map = Map::demo();
    map.enemies.retain(|unit| !unit.counts());
    map.enemies[0].at = (2.0, 1.0);
    let problems = map.problems(&Ground::new(&map.land));
    assert!(problems.iter().any(|problem| problem.who.is_none() && problem.text.1.contains("ningún enemigo")));
    assert!(problems.iter().any(|problem| problem.who == Some(Who::Player) && problem.text.1.contains("encima")));
}

/// Sin pedir otro se juega el archivo de `maps`, con lo último que se le haya guardado.
#[test]
fn the_usual_map_is_the_saved_one() {
    let file = folder().join("sidi-bou-zid.ron");
    assert_eq!(usual_file().as_ref(), Some(&file));
    assert_eq!(Map::usual().unwrap(), Map::load(&file).unwrap());
}

/// Los mapas de antes de que hubiera cielo siguen siendo de tarde y despejados.
#[test]
fn old_maps_get_the_usual_sky() {
    let map =
        Map::parse(r#"(version: 1, name: "x", land: (seed: 3), player: (model: PanzerII, at: (0, 0), heading: 0), enemies: [])"#);
    assert_eq!(map.unwrap().sky, Sky::default());
    // Ni nivel de tripulación: son regulares.
    let demo = Map::parse(
        r#"(version: 1, name: "x", land: (seed: 3), player: (model: PanzerII, at: (0, 0), heading: 0), enemies: [
        (model: Sherman, at: (50, 0), heading: 0), (model: Sherman, at: (90, 0), heading: 0, skill: Rookie)])"#,
    );
    assert_eq!(demo.unwrap().enemies.iter().map(|unit| unit.skill).collect::<Vec<_>>(), [Skill::Regular, Skill::Rookie]);
}

/// La imagen guardada sirve solo para el terreno con el que se hizo.
#[test]
fn the_saved_minimap_belongs_to_one_terrain() {
    let folder = std::env::temp_dir().join(format!("tanquetta-minimapa-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("prueba.ron");
    let land = Land { town: Some(map::Town::default()), ..Land::default() };
    let ground = Ground::new(&land);
    map::minimap::save(&file, &ground).unwrap();
    let image = map::minimap::beside(&file);
    assert!(map::minimap::load(&image, &land) == Some(map::minimap::draw(&ground)));
    let moved = Land { town: Some(map::Town { at: (10.0, 0.0), ..Default::default() }), ..land };
    assert!(map::minimap::load(&image, &moved).is_none());
    assert!(map::minimap::load(&file, &moved).is_none(), "no hay archivo");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// El mapa del pueblo que viene con el juego: nadie aparece adentro de una casa y hay a quién buscar.
#[test]
fn the_town_map_is_ready_to_play() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../maps/saint-aurele.ron");
    let map = Map::load(&file).unwrap();
    let ground = Ground::new(&map.land);
    let problems = map.problems(&ground);
    assert!(problems.is_empty(), "{:?}", problems.iter().map(|problem| &problem.text.1).collect::<Vec<_>>());
    let town = ground.town().unwrap();
    assert!(!town.covers(map.player.position()) || !town.inside(map.player.position(), 0.0));
    assert_eq!(map.enemies.iter().filter(|unit| unit.counts() && town.inside(unit.position(), 0.0)).count(), 8);
}
