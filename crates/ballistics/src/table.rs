use glam::DVec3;

use crate::{Environment, Round, Shot};

/// Separación entre filas de la tabla, en metros.
const SPACING: f64 = 25.0;

/// Cómo pegarle a algo que está a cierta distancia y a la misma altura que el cañón.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solution {
    pub range: f64,
    /// Elevación del cañón, en radianes.
    pub elevation: f64,
    pub time: f64,
    /// Velocidad al llegar, en m/s.
    pub speed: f64,
    /// Ángulo de caída respecto de la horizontal, en radianes.
    pub descent: f64,
}

/// Tabla de tiro de una munición, calculada con el mismo integrador que mueve los proyectiles.
#[derive(Clone, Debug)]
pub struct FiringTable {
    rows: Vec<Solution>,
}

impl FiringTable {
    /// Desde 0 hasta `max_range` metros. Se corta antes si la munición no llega.
    pub fn new(round: &Round, environment: &Environment, max_range: f64) -> Self {
        // Las tablas son para aire quieto: corregir el viento es trabajo del artillero.
        let calm = Environment { wind: DVec3::ZERO, latitude: None, ..*environment };
        let mut rows = vec![Solution { range: 0.0, elevation: 0.0, time: 0.0, speed: round.muzzle_velocity, descent: 0.0 }];
        let mut elevation = 0.0;
        for i in 1..=(max_range / SPACING).ceil() as usize {
            let Some(solution) = solve(round, &calm, i as f64 * SPACING, elevation) else { break };
            elevation = solution.elevation;
            rows.push(solution);
        }
        Self { rows }
    }

    pub fn max_range(&self) -> f64 {
        self.rows.last().map_or(0.0, |row| row.range)
    }

    /// Solución para una distancia cualquiera, o `None` si queda fuera de la tabla.
    pub fn at(&self, range: f64) -> Option<Solution> {
        if !(0.0..=self.max_range()).contains(&range) {
            return None;
        }
        let i = ((range / SPACING) as usize).min(self.rows.len().saturating_sub(2));
        let (a, b) = (self.rows.get(i)?, self.rows.get(i + 1)?);
        let mix = |a: f64, b: f64| a + (b - a) * (range - i as f64 * SPACING) / SPACING;
        Some(Solution {
            range,
            elevation: mix(a.elevation, b.elevation),
            time: mix(a.time, b.time),
            speed: mix(a.speed, b.speed),
            descent: mix(a.descent, b.descent),
        })
    }
}

/// Busca la elevación corrigiendo el error de altura al llegar.
fn solve(round: &Round, environment: &Environment, range: f64, guess: f64) -> Option<Solution> {
    let mut elevation = guess;
    for _ in 0..30 {
        let (sin, cos) = f64::sin_cos(elevation);
        let shot = Shot::fire(round, DVec3::ZERO, DVec3::new(0.0, sin, -cos), DVec3::ZERO).at_range(environment, range)?;
        let error = shot.position.y;
        if error.abs() < 1e-4 {
            let descent = f64::atan2(-shot.velocity.y, shot.velocity.with_y(0.0).length());
            return Some(Solution { range, elevation, time: shot.time, speed: shot.velocity.length(), descent });
        }
        elevation -= error / range;
        if elevation > 0.7 {
            return None;
        }
    }
    None
}
