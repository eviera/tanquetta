//! El artillero enemigo: estima la distancia, apunta, tira y corrige.
//!
//! Los errores son los de verdad. A ojo se calcula mal la distancia, y el tiro sale largo o corto; no se adivina bien cuánto se va a
//! mover el blanco; y la puntería tarda en asentarse. Después de cada tiro ve dónde cayó y corrige. Con láser, como en el Abrams,
//! los dos primeros errores casi no existen.

use avian3d::prelude::*;
use bevy::prelude::*;
use map::Crew;

use super::watch::{Lines, Lookout};
use crate::{
    controls::Player,
    damage::Damage,
    vehicle::{Tank, Turret, VehicleState, spec::Reticle},
    weapons::{Armament, Dice, Trigger, muzzles},
};

/// Con el cañón más cerca que esto del ángulo pedido, en radianes, el blanco está en la mira.
const ON_TARGET: f32 = 0.004;
/// Cuánto más grande es el error de puntería al empezar a apuntar que cuando termina.
const FLURRY: f32 = 4.0;
/// Cada cuánto revisa si hay algo delante del cañón y si conviene otra munición, en segundos.
const CHECK: f32 = 0.3;
const REVIEW: f32 = 3.0;

#[derive(Component)]
pub struct Gunner {
    /// Error al estimar la distancia, como fracción, y la distancia a la que se hizo.
    ranging: f32,
    measured: Option<f32>,
    /// Hacia dónde se le va la puntería, en desvíos típicos: costado y altura.
    drift: Vec2,
    /// Parte de la anticipación que calcula.
    lead: f32,
    /// Segundos que lleva con el blanco en la mira.
    steady: f32,
    /// Segundos que le quedan a la ráfaga.
    burst: f32,
    /// Tiros a este blanco.
    shots: u32,
    /// Segundos hasta volver a revisar el camino del tiro y la munición, y si el camino está libre.
    check: f32,
    review: f32,
    free: bool,
}

impl Gunner {
    pub fn new(crew: &Crew) -> Self {
        Self {
            ranging: 0.0,
            measured: None,
            drift: Vec2::ZERO,
            lead: crew.lead,
            steady: 0.0,
            burst: 0.0,
            shots: 0,
            check: 0.0,
            review: 0.0,
            free: false,
        }
    }

    /// Un blanco nuevo: todo de cero.
    fn start(&mut self, crew: &Crew, distance: f32, dice: &mut Dice) {
        *self = Self::new(crew);
        self.measured = Some(distance);
        self.ranging = crew.ranging * bell(dice).x;
        self.lead = crew.lead * (1.0 + 0.3 * bell(dice).x);
        self.drift = bell(dice);
    }

    /// Vio dónde cayó el tiro.
    fn correct(&mut self, crew: &Crew, dice: &mut Dice) {
        let left = 1.0 - (crew.correction * dice.range(0.7, 1.1)).min(1.0);
        self.ranging *= left;
        self.lead += (1.0 - self.lead) * 0.5 * crew.correction;
        self.drift = bell(dice);
        (self.steady, self.shots, self.review) = (0.0, self.shots + 1, 0.0);
    }
}

fn bell(dice: &mut Dice) -> Vec2 {
    // Sin los casos rarísimos: nadie apunta a cualquier lado.
    let [x, y] = dice.normal();
    Vec2::new(x as f32, y as f32).clamp(Vec2::splat(-2.2), Vec2::splat(2.2))
}

/// La munición que más perfora a esa distancia. No cambia por una diferencia chica: recargar lleva tiempo.
fn best_round(armament: &Armament, range: f32) -> Option<usize> {
    let gun = &armament.cannon;
    let capacity = |round: usize| gun.capacity(round, range as f64);
    let rounds = (0..gun.weapon.rounds.len()).filter(|&round| armament.remaining(round) > 0);
    let best = rounds.max_by(|&a, &b| capacity(a).total_cmp(&capacity(b)))?;
    (armament.remaining(gun.selected()) == 0 || capacity(best) > 1.15 * capacity(gun.selected())).then_some(best)
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn serve_guns(
    time: Res<Time>,
    lines: Lines,
    mut dice: ResMut<Dice>,
    player: Query<Entity, With<Player>>,
    mut crews: Query<(
        Entity,
        &Lookout,
        &mut Gunner,
        &Tank,
        &mut Turret,
        &mut Armament,
        &mut Trigger,
        &VehicleState,
        (&Position, &Rotation, &LinearVelocity),
        Option<&Damage>,
    )>,
) {
    let dt = time.delta_secs();
    for (tank, lookout, mut gunner, Tank(spec), mut turret, mut armament, mut trigger, state, body, damage) in &mut crews {
        let (gunner, crew) = (&mut *gunner, lookout.crew);
        trigger.main = false;
        if damage.is_some_and(|damage| !damage.condition.can_shoot(&damage.armor)) {
            turret.target = None;
            continue;
        }
        let Some(contact) = lookout.engaged() else {
            gunner.measured = None;
            armament.sight = Some(0.0);
            if let Some(cue) = lookout.cue() {
                turret.target = Some(cue);
            }
            continue;
        };
        let (position, rotation, velocity) = body;
        let place = Transform::from_translation(position.0).with_rotation(rotation.0);
        let [(muzzle, _), _] = muzzles(spec, &turret, place);
        let distance = contact.at.distance(muzzle);
        let laser = spec.turret.sight.as_ref().is_some_and(|sight| sight.reticle == Reticle::Laser);

        match gunner.measured {
            None => gunner.start(crew, distance, &mut dice),
            // Si el blanco se alejó o se acercó, lo aprendido con los tiros anteriores sirve menos.
            Some(before) if (distance / before - 1.0).abs() > 0.15 => {
                gunner.measured = Some(distance);
                gunner.ranging += 0.5 * crew.ranging * bell(&mut dice).x;
            }
            _ => {}
        }

        gunner.review -= dt;
        if gunner.review <= 0.0 && gunner.burst <= 0.0 {
            gunner.review = REVIEW;
            // Una tripulación verde usa la que tiene puesta mientras le quede.
            let empty = armament.remaining(armament.cannon.selected()) == 0;
            // Y nadie descarga el cañón antes del primer tiro: sale con lo que haya puesto.
            if ((crew.picks_ammo && gunner.shots > 0) || empty)
                && let Some(round) = best_round(&armament, distance).filter(|&round| round != armament.slot())
            {
                trigger.select = Some(round);
            }
        }

        let table = armament.cannon.table();
        let farthest = table.max_range() as f32;
        let range = if laser { distance } else { distance * (1.0 + gunner.ranging) }.clamp(1.0, farthest);
        let flight = table.at(range as f64).map_or(0.0, |solution| solution.time as f32);
        let moving = contact.velocity.with_y(0.0);
        let ahead = if laser { (moving - velocity.0.with_y(0.0)) * flight } else { moving * gunner.lead * flight };
        let half_blind = damage.is_some_and(|damage| damage.condition.half_blind(&damage.armor));
        let (right, way) = ((contact.at - muzzle).cross(Vec3::Y).normalize_or_zero(), (contact.at - muzzle) / distance);
        let across = moving.dot(right).abs();

        // Cuánto se toma para apuntar: de cerca se apura, y a un blanco que se cruza le cuesta más.
        let hurry = (distance / 300.0).clamp(0.35, 1.2) * if gunner.shots == 0 { 1.0 } else { 0.5 };
        let patience = crew.aim * hurry * if laser { 1.0 } else { 1.0 + across / 8.0 };
        let settled = 1.0 + FLURRY * (-3.0 * gunner.steady / patience).exp();
        let lay = crew.lay * 1e-3 * settled * if half_blind { 2.5 } else { 1.0 };
        let error = (right * gunner.drift.x + right.cross(way) * gunner.drift.y) * lay * distance;
        turret.target = Some(contact.at + ahead + error);
        armament.sight = Some(range as f64);

        // Sin estabilizador hay que estar quieto para apuntar.
        let still = laser || (state.motion.speed.abs() < 0.3 && state.motion.yaw_rate.abs() < 0.08);
        let on_target = turret.lag < ON_TARGET;
        if contact.visible() && on_target && still {
            gunner.steady += dt;
        } else {
            gunner.steady = (gunner.steady - 2.0 * dt).max(0.0);
        }
        if gunner.burst > 0.0 {
            gunner.burst -= dt;
            trigger.main = contact.visible() && armament.cannon.loaded() > 0;
            if !trigger.main || gunner.burst <= 0.0 {
                gunner.burst = 0.0;
                gunner.correct(crew, &mut dice);
            }
            continue;
        }
        if gunner.steady < patience || armament.cannon.loaded() == 0 || trigger.select.is_some() || distance > farthest {
            continue;
        }
        gunner.check -= dt;
        if gunner.check <= 0.0 {
            gunner.check = CHECK;
            // El tiro va por arriba de la línea recta: se revisa en dos tramos.
            let crest = muzzle.midpoint(contact.at) + Vec3::Y * 9.81 * flight * flight / 8.0;
            let pair = [tank, player.single().unwrap_or(tank)];
            gunner.free = lines.free(muzzle, crest, pair) && lines.free(crest, contact.at, pair);
        }
        if gunner.free {
            let weapon = &armament.cannon.weapon;
            // Con el automático, ráfagas cortas.
            let rounds = if weapon.magazine > 1 { dice.range(3.0, 6.0).floor() } else { 1.0 };
            gunner.burst = ((rounds - 0.5) * 60.0 / weapon.fire_rate as f32).min(rounds * 0.3);
            gunner.check = 0.0;
            trigger.main = true;
        }
    }
}
