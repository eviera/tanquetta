use super::*;

fn towns() -> Vec<Layout> {
    let recipes = (0..10).map(|seed| Town {
        at: (40.0 * seed as f32 - 100.0, 30.0),
        seed,
        turn: 37.0 * seed as f32,
        streets: [(5, 6), (3, 4), (6, 5), (2, 2), (8, 8)][seed as usize % 5],
        winding: seed as f32 / 9.0,
    });
    recipes.map(Layout::new).collect()
}

/// Ninguna casa pisa la calle ni se mete en otra, más allá de lo que se enciman dos vecinas pegadas.
#[test]
fn houses_keep_off_the_streets_and_each_other() {
    for layout in towns() {
        let plans: Vec<_> = layout.buildings.iter().map(Building::footprint).collect();
        for (i, plan) in plans.iter().enumerate() {
            for corner in plan.corners() {
                assert!(layout.field.off_street(corner) > 1.0, "{:?} pisa la calle", layout.buildings[i]);
            }
            for other in &plans[i + 1..] {
                assert!(plan.overlap(other) < 0.5, "encimadas");
            }
        }
    }
}

/// Un pueblo de cinco por seis tiene de todo: iglesia, municipalidad, negocios en el centro y casas bajas y galpones en las afueras.
#[test]
fn it_has_what_a_town_needs() {
    for layout in towns().iter().filter(|layout| layout.town.streets == (5, 6)) {
        let count = |wanted: fn(Purpose) -> bool| layout.buildings.iter().filter(|house| wanted(house.purpose)).count();
        let (shops, homes) =
            (count(|p| matches!(p, Purpose::Shop(_))), count(|p| matches!(p, Purpose::House | Purpose::Cottage)));
        let work = count(|p| matches!(p, Purpose::Barn | Purpose::Store(_)));
        println!("{} casas: {shops} negocios, {homes} viviendas, {work} galpones y depósitos", layout.buildings.len());
        assert_eq!((count(|p| p == Purpose::Church), count(|p| p == Purpose::TownHall)), (1, 1));
        assert!(layout.buildings.len() > 110 && shops > 15 && homes > 50 && work > 6);
        let far = |wanted: fn(Purpose) -> bool| {
            let middle = layout.square.iter().sum::<Vec2>() / 4.0;
            let all: Vec<_> =
                layout.buildings.iter().filter(|house| wanted(house.purpose)).map(|house| house.at.distance(middle)).collect();
            all.iter().sum::<f32>() / all.len() as f32
        };
        assert!(far(|p| matches!(p, Purpose::Shop(_))) < 0.8 * far(|p| p == Purpose::Cottage), "los negocios van en el centro");
    }
}

/// Un Abrams, el más ancho, llega por las calles de cualquier punta a cualquier otra.
#[test]
fn a_tank_can_reach_every_street() {
    for layout in towns() {
        let start = layout.streets[0].points[0];
        for street in &layout.streets {
            for at in street.points.iter().step_by(4) {
                if !layout.covers(*at) {
                    continue;
                }
                let way = layout.route(start, *at, 2.3, &[]).unwrap_or_else(|| panic!("no se llega a {at}"));
                assert!(way.iter().all(|&point| layout.room(point) > 2.2), "pasa por una casa");
                assert!(way.last() == Some(at) && way.windows(2).all(|pair| pair[0].distance(pair[1]) < 4.5));
            }
        }
    }
}

/// Hay patios a los que se puede entrar: ahí se esconden los tanques.
#[test]
fn some_yards_are_open() {
    for layout in towns().iter().filter(|layout| layout.town.streets == (5, 6)) {
        let start = layout.streets[0].points[0];
        let behind = |house: &&Building| {
            let yard = house.at - house.front * (house.depth / 2.0 + 5.0);
            layout.inside(yard, 0.0)
                && layout.field.off_street(yard) > 8.0
                && layout.room(yard) > 2.4
                && layout.route(start, yard, 2.0, &[]).is_some()
        };
        let open = layout.buildings.iter().filter(behind).count();
        println!("{open} patios con entrada");
        assert!(open >= 12, "solo {open}");
    }
}

#[test]
fn the_same_recipe_gives_the_same_town() {
    let town = Town { seed: 5, ..Town::default() };
    let (a, b) = (Layout::new(town), Layout::new(town));
    assert!(a.buildings == b.buildings && a.props.len() == b.props.len() && a.field.spots == b.field.spots);
    assert!(Layout::new(Town { seed: 6, ..town }).buildings != a.buildings);
}

#[test]
fn rays_enter_a_footprint_where_they_should() {
    let plan = Footprint { at: Vec2::new(10.0, 0.0), half: Vec2::new(2.0, 3.0), along: Vec2::X };
    assert_eq!(plan.hit(Vec2::ZERO, Vec2::X, 50.0), Some(8.0));
    assert_eq!(plan.hit(Vec2::ZERO, Vec2::X, 7.0), None);
    assert_eq!(plan.hit(Vec2::ZERO, Vec2::Y, 50.0), None);
    assert!((plan.distance(Vec2::new(10.0, 5.0)) - 2.0).abs() < 1e-5 && plan.distance(plan.at) < 0.0);
}
