//! Choques: cuánta energía se lleva un tanque al golpear contra otro, contra una roca, una pared o el suelo, y qué le rompe.
//!
//! La energía sale de las masas y de la velocidad con la que se cierran en el punto de contacto, justo antes del golpe. Apoyarse o
//! empujar no lastima. Un tanque pesado casi no siente a uno liviano, y al revés sí: lo que daña es la energía por kilo propio.

use armor::Event;
use avian3d::prelude::*;
use bevy::{platform::collections::HashMap, prelude::*};

use super::{Damage, Dying, TankHit, broken_label, fate_label};
use crate::{
    lang::Lang,
    scatter::Rock,
    tank::TankModel,
    town::Masonry,
    vehicle::{Tank, Turret},
    weapons::{Dice, projectile::Surface},
    world::Scenery,
};

/// Velocidad desde la que un contacto es un golpe, en m/s.
const TOUCH: f32 = 1.0;
/// Segundos en los que los toques contra lo mismo son un solo choque.
const SAME: f32 = 0.4;
/// El suelo recibe muchos roces al andar: solo cuentan las caídas y los topetazos, en m/s.
const FALL: f32 = 4.0;

/// Un tanque se golpeó contra algo.
#[derive(Message, Clone, Debug)]
pub struct Crash {
    pub tank: Entity,
    /// Joules que se llevó, y joules por kilo de su peso.
    pub energy: f32,
    pub severity: f32,
    /// Dónde lo tocaron, en sus ejes.
    pub points: Vec<Vec3>,
    /// Contra qué, y dónde en el mundo.
    pub against: Surface,
    pub place: Vec3,
}

/// Los choques recientes: el tanque, contra qué, y hace cuánto.
#[derive(Resource, Default)]
pub struct Recent(HashMap<(Entity, Entity), f32>);

type Matter = (Has<Tank>, Has<TankModel>, Has<Rock>, Has<Masonry>, Has<Scenery>);

/// Parte de la energía que se lleva el tanque según contra qué choca. ESTIMADO: una pared cede y absorbe una parte, y entre dos
/// tanques se reparte. Contra el borde invisible del mapa, nada.
fn share((tank, model, rock, masonry, ground): (bool, bool, bool, bool, bool)) -> Option<(Surface, f32)> {
    match () {
        _ if tank || model => Some((Surface::Steel, 0.5)),
        _ if rock => Some((Surface::Rock, 1.0)),
        _ if masonry => Some((Surface::Masonry, 0.6)),
        _ if ground => Some((Surface::Sand, 0.5)),
        _ => None,
    }
}

/// Busca los golpes de este paso.
pub fn feel(
    time: Res<Time>,
    collisions: Collisions,
    tanks: Query<(&Tank, &Position, &Rotation)>,
    matter: Query<Matter>,
    mut recent: ResMut<Recent>,
    mut crashes: MessageWriter<Crash>,
) {
    let dt = time.delta_secs();
    recent.0.retain(|_, age| {
        *age += dt;
        *age < SAME
    });
    // Casco, orugas, torreta y cañón son formas distintas: lo de todas contra lo mismo es un solo golpe.
    let mut blows: HashMap<(Entity, Entity), (f32, Vec3, Vec<Vec3>)> = HashMap::default();
    for pair in collisions.iter().filter(|pair| pair.is_touching()) {
        let (Some(a), Some(b)) = (pair.body1, pair.body2) else { continue };
        for manifold in &pair.manifolds {
            for point in manifold.points.iter().filter(|point| point.normal_speed < -TOUCH && point.normal_impulse > 0.0) {
                for (own, other) in [(a, b), (b, a)] {
                    if tanks.contains(own) {
                        let blow = blows.entry((own, other)).or_insert((0.0, manifold.normal, Vec::new()));
                        if -point.normal_speed > blow.0 {
                            (blow.0, blow.1) = (-point.normal_speed, manifold.normal);
                        }
                        blow.2.push(point.point);
                    }
                }
            }
        }
    }
    for ((own, other), (speed, normal, points)) in blows {
        let Some((against, share)) = matter.get(other).ok().and_then(share) else { continue };
        if (against == Surface::Sand && speed < FALL) || recent.0.contains_key(&(own, other)) {
            continue;
        }
        let place = points.iter().sum::<Vec3>() / points.len() as f32;
        // Lo que cuesta empujar a cada uno desde ahí: de refilón, el tanque gira en vez de frenarse, y el golpe es menor.
        let yielding = |body: Entity| {
            tanks.get(body).map_or(0.0, |(Tank(spec), position, _)| {
                1.0 / spec.mass + (place - position.0).cross(normal).y.powi(2) / spec.yaw_inertia()
            })
        };
        let Ok((Tank(spec), position, rotation)) = tanks.get(own) else { continue };
        let energy = share * 0.5 * speed * speed / (yielding(own) + yielding(other));
        recent.0.insert((own, other), 0.0);
        let inverse = rotation.0.inverse();
        crashes.write(Crash {
            tank: own,
            energy,
            severity: energy / spec.mass,
            points: points.into_iter().map(|point| inverse * (point - position.0)).collect(),
            against,
            place,
        });
    }
}

/// Le aplica cada golpe al tanque que lo recibió.
pub fn hurt(
    mut commands: Commands,
    lang: Res<Lang>,
    mut dice: ResMut<Dice>,
    mut crashes: MessageReader<Crash>,
    mut hits: MessageWriter<TankHit>,
    mut tanks: Query<(&mut Damage, &Tank, &Turret), Without<Dying>>,
) {
    for crash in crashes.read() {
        let Ok((mut damage, Tank(spec), turret)) = tanks.get_mut(crash.tank) else { continue };
        let Damage { armor, condition } = &mut *damage;
        let before = condition.health.clone();
        let turret = armor::Turret { pivot: Vec3::from(spec.turret.pivot).as_dvec3(), yaw: turret.yaw as f64 };
        let points: Vec<_> = crash.points.iter().map(|point| point.as_dvec3()).collect();
        let events = condition.crash(armor, &turret, &points, crash.severity as f64, &mut || dice.roll());
        // Lo que más sufrió.
        let lost = |i: usize| before[i] - condition.health[i];
        let Some(worst) = (0..before.len()).filter(|&i| lost(i) > 0.0).max_by(|&a, &b| lost(a).total_cmp(&lost(b))) else {
            continue;
        };
        let (label, part) = (lang.of(("Crash", "Choque")), lang.part(&armor.components[worst].name));
        let left = (condition.health[worst] * 100.0).ceil();
        let mut text = lang.of((format!("{label}: {part} at {left:.0}%"), format!("{label}: {part} al {left:.0} %")));
        let mut broken = Vec::new();
        for event in events {
            match event {
                Event::Broken(i) => {
                    let part = &armor.components[i];
                    text = format!("{}: {}", lang.of(broken_label(part.kind)), lang.part(&part.name));
                    if let armor::Kind::Track(side) = part.kind {
                        // Los eslabones que faltan, por donde le pegaron.
                        let near = |point: &&Vec3| (point.x - part.center.0 as f32).abs();
                        let at = crash.points.iter().min_by(|a, b| near(a).total_cmp(&near(b))).copied().unwrap_or_default();
                        broken.push((side, at));
                    }
                }
                Event::Doomed(fate) => {
                    text = lang.of(fate_label(fate)).into();
                    commands.entity(crash.tank).insert(Dying::new(fate));
                }
                _ => {}
            }
        }
        hits.write(TankHit { tank: crash.tank, text: text.clone(), broken_track: broken.pop() });
        for track in broken {
            hits.write(TankHit { tank: crash.tank, text: text.clone(), broken_track: Some(track) });
        }
    }
}
