//! Imprime las tablas de tiro del Panzer II: `cargo run -p ballistics --example tabla`

use ballistics::{Environment, FiringTable, Shot, Weapon};
use glam::DVec3;

fn main() {
    let environment = Environment::default();
    for weapon in [Weapon::kwk_30(), Weapon::mg_34()] {
        for round in &weapon.rounds {
            println!("\n{} · {} · {:.0} m/s", weapon.name, round.name, round.muzzle_velocity);
            println!("{:>8} {:>9} {:>10} {:>9} {:>11}", "metros", "segundos", "velocidad", "caída", "elevación");
            let table = FiringTable::new(round, &environment, 2000.0);
            for range in [100.0, 200.0, 300.0, 400.0, 500.0, 600.0, 800.0, 1000.0, 1200.0, 1500.0, 2000.0] {
                let Some(solution) = table.at(range) else { break };
                let level = Shot::fire(round, DVec3::ZERO, DVec3::NEG_Z, DVec3::ZERO).at_range(&environment, range);
                let drop = level.map_or(f64::NAN, |shot| -shot.position.y);
                let elevation = solution.elevation.to_degrees();
                println!("{range:>8.0} {:>9.2} {:>10.0} {drop:>9.2} {elevation:>10.2}°", solution.time, solution.speed);
            }
        }
    }
}
