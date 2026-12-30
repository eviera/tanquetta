//! Cada zona del Sherman contra cada munición, comparada con la sección 5 de `CLAUDE.md`.

use armor::*;
use ballistics::{Environment, Shot, Weapon};
use glam::DVec3;

struct Rng(u64);
impl Rng {
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn round(name: &str) -> ballistics::Round {
    [
        Weapon::kwk_30(),
        Weapon::mg_34(),
        Weapon::kwk_36(),
        Weapon::m3_75mm(),
        Weapon::m1919a4(),
        Weapon::m256_120mm(),
        Weapon::m240(),
    ]
    .iter()
    .find_map(|weapon| weapon.round(name).cloned())
    .expect("munición")
}

fn speed(name: &str, range: f64) -> f64 {
    Shot::fire(&round(name), DVec3::ZERO, DVec3::NEG_Z, DVec3::ZERO)
        .at_range(&Environment::default(), range)
        .unwrap()
        .velocity
        .length()
}

const TURRET: Turret = Turret { pivot: DVec3::new(0.0, 1.985, 0.04), yaw: 0.0 };

/// Un tiro de frente a la superficie, con `angle` grados de desvío.
fn hit(part: Part, point: DVec3, normal: DVec3, angle: f64, speed: f64) -> Hit {
    let normal = normal.normalize();
    let side = normal.any_orthonormal_vector();
    let (sin, cos) = angle.to_radians().sin_cos();
    Hit { part, side: None, point, direction: -normal * cos + side * sin, normal, speed, turret: TURRET }
}

/// Qué fracción de cien tiros perfora.
fn rate(name: &str, hit: Hit) -> f64 {
    let (armor, penetrator, mut rng) = (Armor::sherman(), Penetrator::new(&round(name)), Rng(7));
    let through = (0..100).filter(|_| strike(&armor, &penetrator, &hit, &mut || rng.roll()).verdict == Verdict::Penetrated);
    through.count() as f64 / 100.0
}

const ZONES: [(&str, Part, DVec3, DVec3, f64); 10] = [
    ("frente superior", Part::Hull, DVec3::new(0.3, 1.5, -2.3), DVec3::new(0.0, 0.7, -0.7), 51.0),
    ("frente inferior", Part::Hull, DVec3::new(0.0, 0.8, -2.9), DVec3::NEG_Z, 51.0),
    ("costado", Part::Hull, DVec3::new(1.3, 1.4, 0.2), DVec3::X, 38.0),
    ("parte trasera", Part::Hull, DVec3::new(0.0, 1.4, 2.7), DVec3::Z, 38.0),
    ("techo del casco", Part::Hull, DVec3::new(0.8, 1.95, 0.3), DVec3::Y, 19.0),
    ("tapa del motor", Part::Hull, DVec3::new(0.3, 1.8, 1.8), DVec3::Y, 13.0),
    ("frente de la torreta", Part::Turret, DVec3::new(0.6, 2.4, -0.9), DVec3::NEG_Z, 76.0),
    ("costado de la torreta", Part::Turret, DVec3::new(1.0, 2.4, 0.2), DVec3::X, 51.0),
    ("parte trasera de la torreta", Part::Turret, DVec3::new(0.0, 2.4, 1.2), DVec3::Z, 51.0),
    ("mantelete", Part::Gun, DVec3::new(0.2, 2.3, -1.1), DVec3::NEG_Z, 76.0),
];

#[test]
fn every_zone_has_its_historical_thickness() {
    let (armor, mut rng) = (Armor::sherman(), Rng(3));
    let penetrator = Penetrator::new(&round("Pzgr. 39"));
    for (name, part, point, normal, thickness) in ZONES {
        let report = strike(&armor, &penetrator, &hit(part, point, normal, 0.0, 700.0), &mut || rng.roll());
        assert_eq!((report.plate.as_str(), report.thickness), (name, thickness));
    }
}

/// «La Pzgr. 39 no perfora el casco ni la torreta por el frente, el costado o atrás, a ninguna distancia.»
#[test]
fn common_rounds_never_get_through_the_vertical_plates() {
    for (name, part, point, normal, thickness) in ZONES.into_iter().filter(|zone| zone.4 >= 38.0) {
        for (ammunition, range) in [("Pzgr. 39", 5.0), ("Pzgr. 39", 400.0), ("Sprgr. 39", 5.0), ("SmK", 5.0)] {
            let rate = rate(ammunition, hit(part, point, normal, 0.0, speed(ammunition, range)));
            assert_eq!(rate, 0.0, "{ammunition} a {range} m contra {name} ({thickness} mm)");
        }
    }
}

/// «La Pzgr. 40 perfora los 38 mm del costado o de atrás solo hasta unos 260 m y con impacto casi perpendicular.»
#[test]
fn tungsten_gets_through_the_side_up_to_260_metres() {
    let side =
        |range, angle| rate("Pzgr. 40", hit(Part::Hull, DVec3::new(1.3, 1.4, 0.2), DVec3::X, angle, speed("Pzgr. 40", range)));
    for range in [100.0, 200.0, 240.0, 260.0, 280.0, 320.0] {
        println!("Pzgr. 40 a {range} m: {:.0} % de frente, {:.0} % a 30°", 100.0 * side(range, 0.0), 100.0 * side(range, 30.0));
    }
    assert!(side(100.0, 0.0) == 1.0 && side(200.0, 0.0) > 0.95);
    assert!((0.2..0.8).contains(&side(255.0, 0.0)));
    assert!(side(330.0, 0.0) < 0.02 && side(200.0, 30.0) < 0.05);
    let front = hit(Part::Hull, DVec3::new(0.3, 1.5, -2.3), DVec3::new(0.0, 0.7, -0.7), 45.0, speed("Pzgr. 40", 50.0));
    assert_eq!(rate("Pzgr. 40", front), 0.0);
}

#[test]
fn grazing_shots_bounce_and_square_ones_do_not() {
    let (armor, penetrator, mut rng) = (Armor::sherman(), Penetrator::new(&round("Pzgr. 39")), Rng(5));
    let mut bounces = |angle| {
        let hit = hit(Part::Hull, DVec3::new(1.3, 1.4, 0.2), DVec3::X, angle, 650.0);
        (0..200).filter(|_| strike(&armor, &penetrator, &hit, &mut || rng.roll()).verdict == Verdict::Ricochet).count()
    };
    assert_eq!((bounces(0.0), bounces(50.0), bounces(80.0)), (0, 0, 200));
    assert!((60..150).contains(&bounces(67.0)));
}

/// Las dos chapas del frente del Panzer II resisten menos que una sola del mismo espesor total.
#[test]
fn two_plates_are_weaker_than_one() {
    let (mut armor, penetrator) = (Armor::panzer_ii(), Penetrator::new(&round("Pzgr. 40")));
    let through = |armor: &Armor, speed: f64| {
        let mut rng = Rng(9);
        let hit = hit(Part::Hull, DVec3::new(0.0, 1.2, -1.9), DVec3::NEG_Z, 0.0, speed);
        (0..200).filter(|_| strike(armor, &penetrator, &hit, &mut || rng.roll()).verdict == Verdict::Penetrated).count()
    };
    let double = through(&armor, 720.0);
    armor.plates[0].layers = vec![34.5];
    let single = through(&armor, 720.0);
    println!("dos chapas: {double} de 200; una sola: {single} de 200");
    assert!(double > single);
}

/// Atrás de la chapa perforada hay cosas, y se dañan solo si la perforó.
#[test]
fn only_what_is_behind_the_hole_gets_hurt() {
    let (armor, mut rng) = (Armor::sherman(), Rng(11));
    let mut names = |ammunition: &str, z: f64| {
        let hit = hit(Part::Hull, DVec3::new(1.3, 1.4, z), DVec3::X, 0.0, speed(ammunition, 60.0));
        let report = strike(&armor, &Penetrator::new(&round(ammunition)), &hit, &mut || rng.roll());
        report.damage.iter().map(|&(i, _)| armor.components[i].name.clone()).collect::<Vec<_>>()
    };
    assert!(names("Pzgr. 40", -0.3).contains(&"munición derecha".into()));
    assert!(names("Pzgr. 40", 1.6).contains(&"tanque de nafta derecho".into()));
    assert!(names("Pzgr. 39", -0.3).is_empty());
}

#[test]
fn turret_parts_turn_with_the_turret() {
    let (armor, mut rng) = (Armor::sherman(), Rng(13));
    // Con la torreta mirando a la izquierda, lo que se ve desde la derecha es su parte trasera.
    let mut hit = hit(Part::Turret, DVec3::new(1.2, 2.4, 0.0), DVec3::X, 0.0, 700.0);
    hit.turret.yaw = std::f64::consts::FRAC_PI_2;
    let report = strike(&armor, &Penetrator::new(&round("Pzgr. 39")), &hit, &mut || rng.roll());
    assert_eq!(report.plate, "parte trasera de la torreta");
}

/// Cuántos tiros hacen falta, y de qué maneras termina.
#[test]
fn a_sherman_can_always_be_worn_down() {
    let armor = Armor::sherman();
    let side = DVec3::new(1.3, 1.4, -0.3);
    let shots = |ammunition: &str, part: Part, point: DVec3, range: f64| {
        let penetrator = Penetrator::new(&round(ammunition));
        let mut counts = Vec::new();
        let mut fates = [0; 4];
        let games = if ammunition == "SmK" { 12 } else { 160 };
        for seed in 1..=games {
            let mut rng = Rng(seed * 7919);
            let mut condition = Condition::new(&armor);
            let mut count = 0;
            while condition.fate.is_none() && count < 9000 {
                let mut hit = hit(part, point, DVec3::X, 25.0 * rng.roll(), speed(ammunition, range));
                hit.point.z += 1.6 * (rng.roll() - 0.5);
                hit.side = Some(Side::Right);
                let report = strike(&armor, &penetrator, &hit, &mut || rng.roll());
                condition.take(&armor, &report, &mut || rng.roll());
                condition.burn(0.3, &mut || rng.roll());
                count += 1;
            }
            fates[condition.fate.unwrap() as usize] += 1;
            counts.push(count);
        }
        counts.sort_unstable();
        println!(
            "{ammunition} a {range} m: mediana {} tiros, de {} a {}; explosión, cook-off, incendio, sin tripulación: {fates:?}",
            counts[counts.len() / 2],
            counts[counts.len() / 20],
            counts[counts.len() * 19 / 20]
        );
        counts[counts.len() / 2]
    };
    let common = shots("Pzgr. 39", Part::Hull, side, 200.0);
    let tungsten = shots("Pzgr. 40", Part::Hull, side, 120.0);
    let explosive = shots("Sprgr. 39", Part::Hull, side, 200.0);
    let track = shots("Pzgr. 39", Part::Track, DVec3::new(1.2, 0.5, 0.0), 200.0);
    let rifle = shots("SmK", Part::Hull, side, 200.0);
    assert!((35..90).contains(&common) && (35..110).contains(&explosive) && (25..90).contains(&track));
    assert!((2..12).contains(&tungsten));
    assert!(rifle > 1000);
}

#[test]
fn fire_spreads_or_goes_out() {
    let armor = Armor::sherman();
    let deck = hit(Part::Hull, DVec3::new(1.3, 1.35, 1.55), DVec3::X, 0.0, 900.0);
    let penetrator = Penetrator::new(&round("Pzgr. 40"));
    let (mut burned, mut saved) = (0, 0);
    for seed in 1..300 {
        let mut rng = Rng(seed * 104_729);
        let mut condition = Condition::new(&armor);
        while !condition.on_fire() && condition.fate.is_none() {
            let report = strike(&armor, &penetrator, &deck, &mut || rng.roll());
            condition.take(&armor, &report, &mut || rng.roll());
        }
        for _ in 0..600 {
            match condition.burn(0.05, &mut || rng.roll()) {
                Some(Event::Extinguished) => saved += 1,
                Some(Event::Doomed(_)) => burned += 1,
                _ => {}
            }
        }
        assert!(!condition.on_fire() || condition.fate.is_some());
    }
    println!("{burned} se quemaron y {saved} se apagaron");
    assert!(burned > saved && saved > 40);
}

/// Sin una oruga, sin motor o sin conductor no se mueve; con la rejilla rota, sí.
#[test]
fn what_leaves_it_unable_to_drive() {
    let armor = Armor::sherman();
    for (i, component) in armor.components.iter().enumerate() {
        let mut condition = Condition::new(&armor);
        assert!(condition.can_drive(&armor));
        condition.health[i] = 0.0;
        let vital = ["conductor", "motor", "transmisión", "oruga izquierda", "oruga derecha"].contains(&component.name.as_str());
        assert_eq!(condition.can_drive(&armor), !vital, "{}", component.name);
    }
}

/// Los recorridos que se dibujan salen de la chapa, van para adentro y solo existen si algo pasó.
#[test]
fn paths_inside_the_tank_match_the_result() {
    let armor = Armor::sherman();
    let point = DVec3::new(1.3, 1.4, 1.5);
    let hit = hit(Part::Hull, point, DVec3::X, 0.0, 1000.0);
    let mut rng = Rng(11);
    let report = strike(&armor, &Penetrator::new(&round("Pzgr. 40")), &hit, &mut || rng.roll());
    assert_eq!(report.verdict, Verdict::Penetrated);
    let (from, to) = report.core.expect("perforó");
    assert!(from == point && to.x < 1.0 && (to - from).normalize().dot(hit.direction) > 0.999);
    assert!((5..=14).contains(&report.splinters.len()));
    assert!(report.splinters.iter().all(|&(from, to)| from == point && to.x < from.x && from.distance(to) < 4.1));

    let report = strike(&armor, &Penetrator::new(&round("Pzgr. 39")), &Hit { speed: 700.0, ..hit }, &mut || rng.roll());
    assert!(report.core.is_none() && report.verdict != Verdict::Penetrated);
}

/// Un tanque que viene golpeado dura menos, pero todavía funciona; uno sin munición nunca explota.
#[test]
fn worn_and_empty_tanks() {
    let armor = Armor::sherman();
    let condition = Condition::worn(&armor, 0.6);
    assert!((condition.integrity - 40.0).abs() < 1e-9 && condition.can_drive(&armor) && condition.fate.is_none());

    let empty = Armor::sherman().without_ammunition();
    assert!(empty.components.iter().all(|component| component.kind != Kind::Ammo));
    let side = hit(Part::Hull, DVec3::new(1.3, 1.4, -0.3), DVec3::X, 0.0, 1000.0);
    let penetrator = Penetrator::new(&round("Pzgr. 40"));
    for seed in 1..200 {
        let (mut rng, mut condition) = (Rng(seed * 7919), Condition::new(&empty));
        while condition.fate.is_none() {
            let report = strike(&empty, &penetrator, &side, &mut || rng.roll());
            condition.take(&empty, &report, &mut || rng.roll());
            condition.burn(0.5, &mut || rng.roll());
        }
        assert!(matches!(condition.fate, Some(Fate::Burn | Fate::KnockedOut)), "{:?}", condition.fate);
    }
}

/// Cuántos tiros de 75 mm aguanta cada tanque, y con qué resultado.
fn duel(armor: &Armor, ammunition: &str, target: (Part, DVec3, DVec3), range: f64) -> (f64, usize) {
    let penetrator = Penetrator::new(&round(ammunition));
    let (part, point, normal) = target;
    let (mut through, mut total, mut counts) = (0, 0, Vec::new());
    for seed in 1..=200 {
        let mut rng = Rng(seed * 7919);
        let mut condition = Condition::new(armor);
        let mut count = 0;
        while condition.fate.is_none() && count < 60 {
            // El tiro llega horizontal: contra una chapa inclinada, eso ya es un ángulo.
            let ahead = normal.with_y(0.0).normalize();
            let (sin, cos) = (20.0 * rng.roll()).to_radians().sin_cos();
            let direction = -ahead * cos + ahead.cross(DVec3::Y) * sin;
            let mut hit = Hit { direction, ..hit(part, point, normal, 0.0, speed(ammunition, range)) };
            hit.point.z += 0.8 * (rng.roll() - 0.5);
            hit.side = Some(Side::Right);
            let report = strike(armor, &penetrator, &hit, &mut || rng.roll());
            through += (report.verdict == Verdict::Penetrated && !report.running_gear) as usize;
            total += 1;
            condition.take(armor, &report, &mut || rng.roll());
            condition.burn(4.5, &mut || rng.roll());
            count += 1;
        }
        counts.push(count);
    }
    counts.sort_unstable();
    (through as f64 / total as f64, counts[100])
}

/// El 75 del Sherman contra el Panzer II y contra otro Sherman.
#[test]
fn the_75_mm_gun_does_what_history_says() {
    let (panzer, sherman) = (Armor::panzer_ii(), Armor::sherman());
    let front = (Part::Hull, DVec3::new(0.2, 1.1, -1.3), DVec3::new(0.0, 0.3, -1.0));
    let side = (Part::Hull, DVec3::new(0.9, 1.1, 0.0), DVec3::X);
    let track = (Part::Track, DVec3::new(1.1, 0.6, 0.0), DVec3::X);
    for name in ["M61", "M72", "M48"] {
        for (zone, target) in [("frente", front), ("costado", side), ("oruga", track)] {
            let (through, shots) = duel(&panzer, name, target, 800.0);
            println!("{name} contra el Panzer II, {zone} a 800 m: perfora {:.0} %, {shots} tiros", 100.0 * through);
            // Un tiro alcanza desde cualquier lado; la explosiva contra la oruga puede necesitar más.
            assert!(shots <= if name == "M48" { 4 } else { 2 }, "{name}, {zone}: {shots}");
        }
    }
    let slope = (Part::Hull, DVec3::new(0.3, 1.5, -2.3), DVec3::new(0.0, 0.7, -0.7));
    let side = (Part::Hull, DVec3::new(1.3, 1.4, 0.2), DVec3::X);
    let track = (Part::Track, DVec3::new(1.25, 0.6, 0.0), DVec3::X);
    for name in ["M61", "M72", "M48"] {
        for (zone, target) in [("frente inclinado", slope), ("costado", side), ("oruga", track)] {
            for range in [300.0, 1000.0] {
                let (through, shots) = duel(&sherman, name, target, range);
                println!("{name} contra el Sherman, {zone} a {range} m: perfora {:.0} %, {shots} tiros", 100.0 * through);
            }
        }
    }
    // De costado entra siempre; de frente, por la inclinación, de lejos ya no.
    assert!(duel(&sherman, "M61", side, 1000.0).0 > 0.95 && duel(&sherman, "M61", side, 1000.0).1 <= 4);
    assert!(duel(&sherman, "M61", slope, 1000.0).0 < 0.2);
    assert!(duel(&sherman, "M48", side, 300.0).0 == 0.0 && duel(&sherman, "M48", side, 300.0).1 > 4);
}

/// Punto y dirección de cada chapa. El ángulo es el del modelo; `duel` tira horizontal, así que va todo como inclinación.
const NOSE: (Part, DVec3, DVec3) = (Part::Hull, DVec3::new(0.3, 1.0, -3.7), DVec3::new(0.0, -0.81, -1.0));
const GLACIS: (Part, DVec3, DVec3) = (Part::Hull, DVec3::new(0.3, 1.4, -2.8), DVec3::new(0.0, 0.99, -0.14));
const CHEEK: (Part, DVec3, DVec3) = (Part::Turret, DVec3::new(0.9, 2.0, -2.0), DVec3::new(0.0, 0.87, -1.0));
const FLANK: (Part, DVec3, DVec3) = (Part::Hull, DVec3::new(1.8, 1.0, 0.3), DVec3::X);
const SKIRT: (Part, DVec3, DVec3) = (Part::Hull, DVec3::new(1.8, 1.0, -2.6), DVec3::X);

/// El cañón del Abrams destruye a los otros dos de un tiro, desde donde sea.
#[test]
fn nothing_from_1943_stops_a_120_mm_gun() {
    let panzer = (Part::Hull, DVec3::new(0.2, 1.1, -1.3), DVec3::new(0.0, 0.3, -1.0));
    let sherman = (Part::Hull, DVec3::new(0.3, 1.5, -2.3), DVec3::new(0.0, 0.7, -0.7));
    for (armor, front) in [(Armor::panzer_ii(), panzer), (Armor::sherman(), sherman)] {
        for name in ["M829A1", "M830A1"] {
            let (through, shots) = duel(&armor, name, front, 3000.0);
            println!("{name} de frente a 3.000 m: perfora {:.0} %, {shots} tiros", 100.0 * through);
            assert!(through > 0.99 && shots <= 2);
        }
    }
}

/// Lo que puede hacerle cada cañón al Abrams, y dónde.
#[test]
fn an_abrams_is_only_open_from_the_side_and_behind() {
    let armor = Armor::m1a2();
    let behind = (Part::Hull, DVec3::new(0.2, 1.1, 3.9), DVec3::Z);
    let rate = |name, target, range| {
        let (through, shots) = duel(&armor, name, target, range);
        println!("{name} a {range} m: perfora {:.0} %, {shots} tiros", 100.0 * through);
        through
    };
    for name in ["Pzgr. 40", "M61", "M72", "M48"] {
        for target in [NOSE, GLACIS, CHEEK] {
            assert_eq!(rate(name, target, 50.0), 0.0, "{name}: {:?}", target.1);
        }
    }
    // De costado, adelante, el faldón también es compuesto.
    assert!(rate("M61", SKIRT, 500.0) < 0.05);
    // Lo que no perfora casi no lo gasta.
    assert!(duel(&armor, "M61", CHEEK, 500.0).1 > 40);
    // Un Sherman de cerca y de costado sí puede, y por atrás también. El Panzer II, de costado, solo a quemarropa.
    assert!(rate("M61", FLANK, 100.0) > 0.9 && rate("M61", behind, 800.0) > 0.9);
    assert!(rate("Pzgr. 40", FLANK, 250.0) < 0.05 && rate("Pzgr. 40", behind, 50.0) > 0.5);
    // Entre dos Abrams, de frente a 2.000 m la flecha no entra en la torreta; de costado, siempre.
    assert!(rate("M829A1", CHEEK, 2000.0) < 0.3 && rate("M829A1", FLANK, 2000.0) > 0.99);
    // La carga hueca perfora igual de cerca que de lejos.
    let flank = |range| rate("M830A1", FLANK, range);
    assert!(flank(100.0) > 0.99 && flank(3500.0) > 0.99 && rate("M830A1", CHEEK, 100.0) == 0.0);
    let jet = Penetrator::new(&round("M830A1"));
    assert_eq!(jet.capacity(1400.0), jet.capacity(700.0));
}

/// Si le pegan a la munición, el fuego sale por los paneles: pierde los tiros, no la tripulación.
#[test]
fn an_abrams_vents_its_ammunition() {
    let armor = Armor::m1a2();
    let bustle = (Part::Turret, DVec3::new(1.4, 2.0, 1.25), DVec3::X);
    for (name, range) in [("M72", 200.0), ("M829A1", 1000.0)] {
        let penetrator = Penetrator::new(&round(name));
        let (mut vented, mut exploded) = (0, 0);
        for seed in 1..=200 {
            let (mut rng, mut condition) = (Rng(seed * 7919), Condition::new(&armor));
            let mut hit = hit(bustle.0, bustle.1, bustle.2, 0.0, speed(name, range));
            hit.turret.pivot = DVec3::new(0.0, 1.498, -0.302);
            let report = strike(&armor, &penetrator, &hit, &mut || rng.roll());
            let events = condition.take(&armor, &report, &mut || rng.roll());
            if events.contains(&Event::Venting) {
                vented += 1;
                // Desde el primer instante se nota: si no, el juego no sabría que está ardiendo.
                assert!(condition.fate.is_none() && condition.can_drive(&armor) && condition.venting() > 0.0);
                condition.burn(1.0, &mut || rng.roll());
                assert!(condition.venting() > 0.9);
                condition.burn(10.0, &mut || rng.roll());
                assert_eq!(condition.venting(), 0.0);
            }
            while condition.fate.is_none() {
                let report = strike(&armor, &penetrator, &hit, &mut || rng.roll());
                condition.take(&armor, &report, &mut || rng.roll());
            }
            exploded += (condition.fate == Some(Fate::Explosion)) as usize;
        }
        println!("{name}: {vented} de 200 ardieron por los paneles, {exploded} explotaron");
        assert!(vented > 60 && exploded == 0);
    }
}

/// Lo que hacía temible al Tiger: el 88 destruye a un Sherman de frente y de lejos, y el 75 no puede devolvérselo.
#[test]
fn the_tiger_outguns_and_outlasts_a_sherman() {
    let (tiger, sherman) = (Armor::tiger(), Armor::sherman());
    let rate = |armor, name, target, range| {
        let (through, shots) = duel(armor, name, target, range);
        println!("{name} a {range} m: perfora {:.0} %, {shots} tiros", 100.0 * through);
        (through, shots)
    };
    let slope = (Part::Hull, DVec3::new(0.3, 1.5, -2.3), DVec3::new(0.0, 0.7, -0.7));
    let flank = (Part::Hull, DVec3::new(1.3, 1.4, 0.2), DVec3::X);
    for name in ["88 mm Pzgr. 39", "88 mm Pzgr. 40"] {
        for (target, range) in [(slope, 500.0), (slope, 1000.0), (flank, 2000.0)] {
            let (through, shots) = rate(&sherman, name, target, range);
            assert!(through > 0.95 && shots <= 2, "{name} a {range} m");
        }
    }
    let front = (Part::Hull, DVec3::new(0.3, 1.5, -2.4), DVec3::new(0.0, 0.16, -1.0));
    let mantlet = (Part::Gun, DVec3::new(0.4, 2.2, -1.1), DVec3::NEG_Z);
    let side = (Part::Hull, DVec3::new(1.57, 1.5, 0.2), DVec3::X);
    let behind = (Part::Hull, DVec3::new(0.3, 1.4, 2.9), DVec3::Z);
    // De frente, la única del Sherman que puede es la M72, y tiene que estar encima: a menos de unos 200 m.
    for (name, range) in [("M61", 100.0), ("M72", 500.0), ("M48", 100.0), ("Pzgr. 40", 100.0)] {
        for target in [front, mantlet] {
            let (through, shots) = rate(&tiger, name, target, range);
            assert!(through < 0.02 && shots > 15, "{name}: {:?}, {shots} tiros", target.1);
        }
    }
    // De costado y de atrás el 75 sí puede, pero solo de cerca. El Panzer II, nunca.
    for target in [side, behind] {
        assert!(rate(&tiger, "M72", target, 100.0).0 > 0.5 && rate(&tiger, "M61", target, 1000.0).0 < 0.05);
        assert_eq!(rate(&tiger, "Pzgr. 40", target, 100.0).0, 0.0);
    }
    // Entre dos Tiger, de frente, a 1.000 m todavía se perforan; y contra el Abrams el 88 no puede de frente.
    assert!(rate(&tiger, "88 mm Pzgr. 39", front, 500.0).0 > 0.5);
    assert_eq!(rate(&Armor::m1a2(), "88 mm Pzgr. 40", CHEEK, 500.0).0, 0.0);
}
