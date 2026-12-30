//! Conductor de los enemigos. Los móviles pasean por su zona hasta que descubren al jugador; entonces frenan para tirar y, según la
//! tripulación, le dan el frente, se corren si les tiran o salen a buscarlo cuando lo pierden de vista. Nunca dejan su zona.
//!
//! Para pasear eligen al azar un punto de su zona al que se llegue derecho, sin rocas, cuestas fuertes ni otros tanques en el medio, van
//! a una velocidad que cambia en cada tramo y a veces se detienen un rato. En un pueblo van por las calles: el camino lo calcula
//! `Layout::route`, que dobla ancho, deja lugar a los costados y rodea a otros tanques. Manejan con los mismos pedidos que el jugador, así
//! que se mueven con la misma física. Una oruga cortada, el motor roto o el conductor herido los dejan quietos.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::{Lookout, watch::Contact};
use crate::{
    damage::{Damage, Dying},
    physics::GRAVITY,
    scatter::Rock,
    tank::TankModel,
    terrain::Terrain,
    vehicle::{
        Driver, Tank, Turret, VehicleState,
        spec::{Reticle, TankSpec},
        turret::{angle_difference, wrap_angle},
    },
    weapons::{Armament, Dice},
};

/// Distancia de cada tramo, en metros.
const LEG: (f32, f32) = (22.0, 75.0);
/// Pendiente máxima de un tramo, como fracción de la gravedad que tira hacia atrás (unos 14°).
const STEEPEST: f32 = 0.24 * GRAVITY;
/// Lugar libre que necesita a cada lado de su camino, en metros.
const MARGIN: f32 = 2.4;
/// Separación con otros tanques, de centro a centro.
const BERTH: f32 = 9.0;
/// Lo mismo entre las casas, donde hay que pasar más cerca.
const TIGHT_BERTH: f32 = 5.4;
/// Lugar a cada lado entre las casas, además de medio ancho del tanque.
const ELBOW: f32 = 0.65;
/// Distancia de cada tramo por el pueblo, en línea recta, y lo más que puede medir el rodeo.
const TOWN_LEG: (f32, f32) = (25.0, 150.0);
const DETOUR: f32 = 260.0;
/// Segundos en el mismo lugar, aunque se mueva, desde los que busca otra cosa que hacer. Dar media vuelta lleva unos diez.
const NOWHERE: f32 = 14.0;
/// Las piedras más bajas que esto pasan por debajo.
const LOW: f32 = 0.35;

/// Ángulo con el enemigo desde el que gira para darle el frente, y con el que se conforma, en radianes. Un frente algo cruzado es
/// todavía más difícil de perforar.
const EXPOSED: f32 = 0.65;
const SQUARE: f32 = 0.30;

/// Zona que recorre un tanque.
#[derive(Component)]
pub struct Patrol {
    home: Vec2,
    radius: f32,
    plan: Plan,
    /// Segundos que lleva con el plan actual, y pidiendo avanzar sin moverse.
    clock: f32,
    stuck: f32,
    /// Dónde estaba la última vez que avanzó algo, y cuánto hace. Descubre al que va y viene en el mismo lugar.
    since: (Vec2, f32),
    /// Maniobras que ya probó para salir de ahí.
    tries: usize,
}

#[derive(Clone, Debug)]
enum Plan {
    /// Quieto, por estos segundos.
    Rest(f32),
    Go {
        /// Los puntos por los que pasa; el último es la llegada.
        way: Vec<Vec2>,
        pace: f32,
        why: Why,
    },
    /// Quieto para pelear, por el tiempo que haga falta.
    Fight,
    /// Una maniobra corta para despegarse de algo.
    BackOff(Driver),
}

/// Para qué va.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    Stroll,
    /// Le tiran: cambia de lugar.
    Shift,
    /// Va a donde vio al jugador por última vez.
    Hunt,
}

impl Patrol {
    pub fn new(home: Vec2, radius: f32) -> Self {
        Self { home, radius, plan: Plan::Rest(2.0), clock: 0.0, stuck: 0.0, since: (home, 0.0), tries: 0 }
    }

    fn change(&mut self, plan: Plan) {
        (self.plan, self.clock, self.stuck, self.since.1) = (plan, 0.0, 0.0, 0.0);
    }
}

/// Algo contra lo que se puede chocar: centro y radio en el plano.
type Obstacle = (Vec2, f32);

fn distance_to_segment(point: Vec2, from: Vec2, to: Vec2) -> f32 {
    let along = to - from;
    let t = ((point - from).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
    point.distance(from + along * t)
}

/// Si se puede ir derecho de un punto al otro.
fn clear_way(terrain: &Terrain, from: Vec2, to: Vec2, obstacles: &[Obstacle]) -> bool {
    let steps = (from.distance(to) / 3.0).ceil() as usize;
    let gentle = (0..=steps).all(|i| {
        let at = from.lerp(to, i as f32 / steps.max(1) as f32);
        let normal = terrain.normal(at.x, at.y, 2.5);
        GRAVITY * normal.xz().length() < STEEPEST
    });
    gentle
        && terrain.town().is_none_or(|town| town.clear(from, to, MARGIN))
        && obstacles.iter().all(|&(center, radius)| {
            // Si ya está al lado de algo, alcanza con no acercarse más.
            distance_to_segment(center, from, to) > radius.min(center.distance(from) - 0.3)
        })
}

/// Lo que hay que saber para elegir un camino.
struct Routes<'a, O: Fn() -> Vec<Obstacle>> {
    terrain: &'a Terrain,
    /// Lo que hay que esquivar en el campo, y los otros tanques.
    obstacles: O,
    tanks: Vec<Vec2>,
    /// Medio ancho del que maneja.
    half: f32,
}

impl<O: Fn() -> Vec<Obstacle>> Routes<'_, O> {
    /// Cómo llegar: por las calles si está en el pueblo, y derecho por el campo.
    fn find(&self, from: Vec2, goal: Vec2) -> Option<Vec<Vec2>> {
        let Some(town) = self.terrain.town().filter(|town| town.covers(from)) else {
            return clear_way(self.terrain, from, goal, &(self.obstacles)()).then(|| vec![goal]);
        };
        // Si la llegada queda en el campo, hasta el borde.
        let goal = (0..10).map(|i| goal.lerp(from, i as f32 / 10.0)).find(|&at| town.covers(at))?;
        let avoid: Vec<_> = self.tanks.iter().map(|&at| (at, TIGHT_BERTH)).collect();
        let way = town.route(from, goal, self.half + ELBOW, &avoid)?;
        let long = way.iter().fold((0.0, from), |(sum, last), &at| (sum + last.distance(at), at)).0;
        (long < DETOUR).then_some(way)
    }

    /// Un lugar al azar de su zona al que se pueda ir.
    fn anywhere(&self, (home, radius): (Vec2, f32), from: Vec2, dice: &mut Dice) -> Option<Vec<Vec2>> {
        let town = self.terrain.town().filter(|town| town.covers(from));
        let leg = if town.is_some() { TOWN_LEG } else { LEG };
        let mut searches = 0;
        for _ in 0..24 {
            // La raíz reparte los puntos parejos en el círculo, en vez de amontonarlos en el centro.
            let reach = radius * dice.range(0.0, 1.0).sqrt();
            let goal = home + Vec2::from_angle(dice.range(0.0, std::f32::consts::TAU)) * reach;
            if !(leg.0..leg.1).contains(&from.distance(goal)) {
                continue;
            }
            if town.is_some_and(|town| town.covers(goal) && town.room(goal) < self.half + ELBOW + 0.4) {
                continue;
            }
            searches += town.is_some() as u32;
            if let Some(way) = self.find(from, goal) {
                return Some(way);
            }
            // Buscar por las calles lleva su tiempo: si no hay suerte, prueba de nuevo más tarde.
            if searches > 3 {
                break;
            }
        }
        None
    }
}

/// Lo que hace con el jugador descubierto. `None` si sigue con lo que estaba haciendo.
fn respond(
    patrol: &Patrol,
    lookout: &mut Lookout,
    contact: &Contact,
    loading: bool,
    here: Vec2,
    way_to: impl Fn(Vec2) -> Option<Vec<Vec2>>,
    elsewhere: impl FnOnce() -> Option<Vec<Vec2>>,
) -> Option<Plan> {
    let crew = lookout.crew;
    if contact.unseen < 1.5 {
        return match &patrol.plan {
            Plan::Go { why: Why::Shift, .. } | Plan::BackOff(_) => None,
            // Se corre mientras recarga, que es cuando no pierde nada.
            _ if crew.shifts && lookout.under_fire && loading => {
                lookout.under_fire = false;
                Some(elsewhere().map_or(Plan::Fight, |way| Plan::Go { way, pace: 1.0, why: Why::Shift }))
            }
            Plan::Fight => None,
            _ => Some(Plan::Fight),
        };
    }
    match &patrol.plan {
        Plan::Go { why: Why::Shift | Why::Hunt, .. } | Plan::BackOff(_) => None,
        // Un rato quieto, por si vuelve a asomar.
        Plan::Fight if contact.unseen < 5.0 || !crew.hunts => None,
        Plan::Fight | Plan::Rest(_) if crew.hunts => {
            // Hasta donde llega su zona, y de a tramos: si no se puede ir derecho, prueba más cerca.
            let quarry = patrol.home + (contact.at.xz() - patrol.home).clamp_length_max(patrol.radius);
            let way = [1.0, 0.6, 0.35]
                .map(|share| here.lerp(quarry, share))
                .into_iter()
                .filter(|goal| goal.distance(here) > 8.0)
                .find_map(way_to);
            Some(way.map_or(Plan::Fight, |way| Plan::Go { way, pace: 0.8, why: Why::Hunt }))
        }
        Plan::Rest(_) | Plan::Fight => None,
        Plan::Go { .. } => Some(Plan::Fight),
    }
}

/// Gira el casco sin avanzar hasta darle el frente a `at`.
fn face(at: Vec3, here: Vec2, ahead: Vec2, state: &VehicleState) -> Driver {
    let error = angle_difference(heading(at.xz() - here), heading(ahead));
    // Una vez que empezó a girar, sigue hasta quedar bien de frente.
    let turning = state.motion.yaw_rate.abs() > 0.08;
    let enough = if turning { SQUARE } else { EXPOSED };
    let steer = if error.abs() > enough { (error * 1.5).clamp(-1.0, 1.0) } else { 0.0 };
    Driver { throttle: halt(state), steer }
}

/// Lo que hay que pedir para frenar, en vez de dejarse llevar.
fn halt(state: &VehicleState) -> f32 {
    let speed = state.motion.speed;
    if speed.abs() > 0.4 { -0.05 * speed.signum() } else { 0.0 }
}

fn heading(v: Vec2) -> f32 {
    f32::atan2(v.x, -v.y)
}

/// Los fijos no se van de su lugar, pero una buena tripulación gira el casco para no mostrar el costado.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn face_the_enemy(
    mut tanks: Query<
        (&Lookout, &mut Driver, &VehicleState, &Position, &Rotation, Option<&Damage>),
        (Without<Patrol>, Without<Dying>),
    >,
) {
    for (lookout, mut driver, state, position, rotation, damage) in &mut tanks {
        let able = damage.is_none_or(|damage| damage.condition.can_drive(&damage.armor));
        let ahead = (rotation.0 * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y);
        *driver = match lookout.engaged() {
            Some(contact) if able && lookout.crew.faces => face(contact.at, position.0.xz(), ahead, state),
            _ => Driver { throttle: halt(state), steer: 0.0 },
        };
    }
}

/// Sigue un camino: apunta el casco a un punto un poco más adelante y afloja antes de cada esquina. Va sacando los puntos que ya pasó.
/// Devuelve también hacia dónde sigue después, para mirar antes de llegar.
fn follow(
    way: &mut Vec<Vec2>,
    (here, ahead, speed): (Vec2, Vec2, f32),
    cornered: bool,
    pace: f32,
    terrain: &Terrain,
    half: Vec2,
) -> (Driver, Vec2) {
    let Some(&goal) = way.last() else { return (Driver::default(), ahead) };
    let town = terrain.town().filter(|town| town.covers(here));
    let Some(town) = town.filter(|_| way.len() > 1) else {
        return (steer_to(goal, here, ahead, pace, here.distance(goal)), goal - here);
    };
    // Lo pasado: hasta el punto más cercano de los próximos.
    let near = (0..way.len().min(8)).min_by(|&a, &b| way[a].distance(here).total_cmp(&way[b].distance(here))).unwrap_or(0);
    way.drain(..near);
    // El más lejano al que se llega derecho sin rozar nada.
    let straight = |at: Vec2| town.clear(here, at, half.x + 0.35);
    let reach = way.iter().take_while(|at| at.distance(here) < 11.0 && straight(**at)).count().max(2).min(way.len());
    let aim = way[reach - 1];
    let later = way.iter().copied().find(|at| at.distance(here) > 17.0).unwrap_or(goal);
    // En un paso angosto no entra atravesado: si tiene que volver, sale marcha atrás hasta donde pueda girar.
    // Si así no salió, prueba girando (`cornered`). Si ya está saliendo, sigue hasta tener lugar de sobra: con un solo límite iría y vendría sin parar.
    let (behind, enough) = if speed < -0.1 { (1.1, 2.2) } else { (1.4, 0.9) };
    if !cornered && (aim - here).angle_to(ahead).abs() > behind && town.room(here) < half.length() + enough {
        let error = angle_difference(heading(aim - here), heading(-ahead));
        let aligned = (1.0 - wrap_angle(error).abs() / 1.2).clamp(0.25, 1.0);
        return (Driver { throttle: -0.55 * aligned, steer: (-1.8 * error).clamp(-1.0, 1.0) }, later - here);
    }
    // Cuánto dobla el camino en los próximos metros.
    let bend = (later - here).angle_to(aim - here).abs();
    let corner = (1.0 - 0.75 * bend).clamp(0.4, 1.0);
    (steer_to(aim, here, ahead, pace * corner * 0.72, here.distance(goal)), later - here)
}

/// Cómo despegarse de lo que lo frena. En el campo, marcha atrás doblando; entre las casas prueba varias maniobras de memoria y elige la
/// que deja más lugar alrededor del casco. Si las anteriores (`tries`) no alcanzaron, sigue con la próxima de la lista.
fn escape(
    terrain: &Terrain,
    spec: &TankSpec,
    (here, ahead): (Vec2, Vec2),
    around: &[Vec2],
    tries: &mut usize,
    dice: &mut Dice,
) -> Driver {
    let Some(town) = terrain.town().filter(|town| town.covers(here)) else {
        return Driver { throttle: -0.8, steer: 0.5 * dice.range(-1.0, 1.0).signum() };
    };
    let half = Vec2::new(spec.inertia_box.0, spec.inertia_box.2) / 2.0;
    let mut room = |gear: f32, turn: f32| {
        let (mut at, mut way) = (here, ahead);
        let mut worst = f32::INFINITY;
        for _ in 0..6 {
            way = Vec2::from_angle(turn * 0.13).rotate(way);
            at += way * gear * 0.6;
            for (i, j) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (0.0, 1.0), (0.0, -1.0)] {
                let corner = at + way * half.y * j + way.perp() * half.x * i;
                let others = around.iter().map(|other| other.distance(corner) - 2.6).fold(f32::INFINITY, f32::min);
                worst = worst.min(town.room(corner).min(others).min(2.0));
            }
        }
        // El final importa más que el principio, donde ya está tocando algo.
        let end = town.room(at + way * half.y * gear).min(town.room(at)).min(4.0);
        worst + 0.4 * end + dice.range(0.0, 0.5)
    };
    let moves = [(-1.0, 0.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, 0.0), (1.0, 1.0), (1.0, -1.0)];
    let mut ranked = moves.map(|(gear, turn)| (room(gear, turn), gear, turn));
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (_, gear, turn) = ranked[*tries % ranked.len()];
    *tries += 1;
    // En marcha atrás el volante gira el casco para el otro lado.
    Driver { throttle: 0.7 * gear, steer: 0.7 * turn * gear }
}

fn steer_to(aim: Vec2, here: Vec2, ahead: Vec2, pace: f32, left: f32) -> Driver {
    let error = angle_difference(heading(aim - here), heading(ahead));
    // Primero apunta el casco, después acelera; al llegar afloja.
    let aligned = (1.0 - wrap_angle(error).abs() / 0.8).clamp(0.0, 1.0);
    let arriving = (left / 14.0).clamp(0.3, 1.0);
    Driver { throttle: pace * aligned * arriving, steer: (error * 1.8).clamp(-1.0, 1.0) }
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn patrol(
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut dice: ResMut<Dice>,
    rocks: Query<&ColliderAabb, With<Rock>>,
    others: Query<(Entity, &Position), With<TankModel>>,
    mut tanks: Query<(
        Entity,
        &mut Patrol,
        &mut Driver,
        &mut Turret,
        &VehicleState,
        &Position,
        &Rotation,
        Option<&Damage>,
        Has<Dying>,
        (&Tank, Option<&mut Lookout>, Option<&Armament>),
    )>,
) {
    let dt = time.delta_secs();
    for (tank, mut patrol, mut driver, mut turret, state, position, rotation, damage, dying, crew) in &mut tanks {
        let (Tank(spec), mut lookout, armament) = crew;
        if dying || damage.is_some_and(|damage| !damage.condition.can_drive(&damage.armor)) {
            *driver = Driver { throttle: halt(state), steer: 0.0 };
            continue;
        }
        patrol.clock += dt;
        let here = position.0.xz();
        let ahead = (rotation.0 * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y);
        let half = Vec2::new(spec.inertia_box.0, spec.inertia_box.2) / 2.0;
        let around: Vec<Vec2> = others.iter().filter(|(other, _)| *other != tank).map(|(_, place)| place.0.xz()).collect();
        let in_town = terrain.town().is_some_and(|town| town.covers(here));

        let (home, radius) = (patrol.home, patrol.radius);
        let obstacles = || {
            let mut obstacles: Vec<_> = around.iter().map(|&at| (at, BERTH)).collect();
            obstacles.extend(rocks.iter().filter_map(|rock| {
                let (center, half) = (rock.center().xz(), (rock.max - rock.min).xz() * 0.5);
                let near = center.distance(home) < radius + LEG.1;
                (near && rock.max.y - terrain.height(center.x, center.y) > LOW).then(|| (center, half.max_element() + MARGIN))
            }));
            obstacles
        };
        let routes = Routes { terrain: &terrain, obstacles, tanks: around.clone(), half: half.x };

        // Con el cañón estabilizado se puede pelear sin dejar de andar.
        let stabilized = spec.turret.sight.as_ref().is_some_and(|sight| sight.reticle == Reticle::Laser);
        let contact = lookout.as_ref().and_then(|lookout| lookout.engaged());
        let rolls = stabilized && lookout.as_ref().is_some_and(|lookout| lookout.crew.shifts);
        let response = match (&mut lookout, contact) {
            (Some(lookout), Some(contact)) if !(rolls && contact.unseen < 1.5) => {
                let loading = armament.is_none_or(|armament| armament.cannon.loaded() == 0);
                let way_to = |goal| routes.find(here, goal);
                let elsewhere = || routes.anywhere((home, radius), here, &mut dice);
                respond(&patrol, lookout, &contact, loading, here, way_to, elsewhere)
            }
            // Se terminó la pelea: vuelve a pasear.
            _ if matches!(patrol.plan, Plan::Fight) => Some(Plan::Rest(3.0)),
            _ => None,
        };
        if let Some(plan) = response {
            patrol.change(plan);
        }

        let idle = lookout.as_ref().is_none_or(|lookout| lookout.contact.is_none() && lookout.cue().is_none());
        let Patrol { plan, clock, stuck, since, tries, .. } = &mut *patrol;
        let mut next = None;
        if since.0.distance(here) > 2.5 {
            (*since, *tries) = ((here, 0.0), 0);
        }
        *driver = match plan {
            Plan::Fight => match contact {
                Some(contact) if lookout.as_ref().is_some_and(|lookout| lookout.crew.faces) => {
                    face(contact.at, here, ahead, state)
                }
                _ => Driver { throttle: halt(state), steer: 0.0 },
            },
            Plan::Rest(seconds) => {
                if *clock > *seconds {
                    let zone = (home, radius);
                    next = Some(match routes.anywhere(zone, here, &mut dice) {
                        Some(way) => {
                            // Mira hacia donde va, más o menos.
                            let first = way.iter().copied().find(|at| at.distance(here) > 12.0).unwrap_or(way[way.len() - 1]);
                            let glance = Vec2::from_angle(dice.range(-0.6, 0.6)).rotate((first - here).normalize_or(ahead));
                            if idle {
                                turret.target = Some(position.0 + Vec3::new(glance.x, 0.03, glance.y) * 2000.0);
                            }
                            Plan::Go { way, pace: dice.range(0.45, 0.95), why: Why::Stroll }
                        }
                        // Encerrado: retrocede un poco y prueba de nuevo.
                        None => Plan::BackOff(escape(&terrain, spec, (here, ahead), &around, tries, &mut dice)),
                    });
                }
                Driver::default()
            }
            Plan::Go { way, pace, .. } => {
                let goal = way.last().copied().unwrap_or(here);
                // Si alguien se cruzó, frena y busca otro camino. En una calle, solo si está justo en el paso.
                let blocked = if in_town {
                    let coming = || way.iter().take_while(|at| at.distance(here) < 12.0);
                    around.iter().any(|other| coming().any(|at| at.distance(*other) < TIGHT_BERTH - 1.2))
                } else {
                    around.iter().any(|&other| (other - here).dot(ahead) > 0.0 && other.distance(here) < BERTH + 5.0)
                };
                *stuck = if state.motion.speed.abs() < 0.3 { *stuck + dt } else { 0.0 };
                since.1 += dt;
                if goal.distance(here) < 4.0 || blocked {
                    // Entre las casas espera poco: si no, tapa la calle.
                    let longest = if blocked && in_town { 2.5 } else { 8.0 };
                    next = Some(Plan::Rest(if dice.range(0.0, 1.0) < 0.4 { 0.3 } else { dice.range(1.0, longest) }));
                    Driver { throttle: halt(state), steer: 0.0 }
                } else if *stuck > (if in_town { 2.5 } else { 5.0 }) || since.1 > NOWHERE {
                    next = Some(Plan::BackOff(escape(&terrain, spec, (here, ahead), &around, tries, &mut dice)));
                    Driver::default()
                } else {
                    let (driver, later) = follow(way, (here, ahead, state.motion.speed), *tries % 2 == 1, *pace, &terrain, half);
                    if in_town && idle {
                        // Entre las casas el peligro está en la próxima esquina.
                        let look = later.normalize_or(ahead);
                        turret.target = Some(position.0 + Vec3::new(look.x, 0.01, look.y) * 2000.0);
                    }
                    driver
                }
            }
            Plan::BackOff(driver) => {
                if *clock > if in_town { 2.2 } else { 3.0 } {
                    next = Some(Plan::Rest(0.4));
                }
                *driver
            }
        };
        if let Some(plan) = next {
            patrol.change(plan);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use armor::Armor;
    use bevy::time::TimeUpdateStrategy;
    use map::{Map, Motion};

    use map::Model;

    use super::*;
    use crate::{
        ai::AiPlugin,
        damage::crash::{self, Crash},
        physics::{GroundPlugin, PhysicsCorePlugin, TICK_RATE},
        vehicle::{VehiclePlugin, spawn_body, spec::TankSpec},
    };

    fn field() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsCorePlugin,
            GroundPlugin,
            VehiclePlugin,
            AiPlugin,
        ))
        .insert_resource(Terrain::default())
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / TICK_RATE)));
        app.finish();
        app.cleanup();
        app.update();
        app
    }

    fn add_sherman(app: &mut App, home: Vec2, radius: f32) -> Entity {
        let place = app.world().resource::<Terrain>().resting_transform(home.x, home.y, 0.0, 1.8);
        let tank = spawn_body(&mut app.world_mut().commands(), Arc::new(TankSpec::sherman()), place, 0.0);
        app.world_mut().flush();
        let damage = Damage::new(Arc::new(Armor::sherman()));
        app.world_mut().entity_mut(tank).insert((TankModel::new(Model::Sherman), damage, Patrol::new(home, radius)));
        tank
    }

    /// Un minuto y medio de paseo: se mueve, no sale de la zona y no vuelca. Con la oruga cortada, se queda.
    #[test]
    fn patrols_its_zone_until_a_track_breaks() {
        let mut app = field();
        let tanks: Vec<_> = Map::demo()
            .enemies
            .iter()
            .filter_map(|unit| {
                let Motion::Patrol(radius) = unit.motion else { return None };
                Some((add_sherman(&mut app, unit.position(), radius), unit.position(), radius))
            })
            .collect();
        assert_eq!(tanks.len(), 2);
        let place = |app: &App, tank: Entity| app.world().get::<Position>(tank).unwrap().0.xz();
        let mut travelled = vec![0.0; tanks.len()];
        let mut last: Vec<Vec2> = tanks.iter().map(|&(tank, ..)| place(&app, tank)).collect();
        for step in 0..(90.0 * TICK_RATE) as usize {
            app.update();
            if step % 60 != 0 {
                continue;
            }
            for (i, &(tank, home, radius)) in tanks.iter().enumerate() {
                let now = place(&app, tank);
                travelled[i] += now.distance(last[i]);
                last[i] = now;
                assert!(now.distance(home) < radius + 12.0, "se fue de su zona: {now}");
                assert!((app.world().get::<Rotation>(tank).unwrap().0 * Vec3::Y).y > 0.9, "se inclinó demasiado");
            }
        }
        println!("recorrido en 90 s: {travelled:?} m");
        assert!(travelled.iter().all(|&metres| metres > 90.0), "casi no se movió: {travelled:?}");

        let tank = tanks[0].0;
        let mut entity = app.world_mut().entity_mut(tank);
        let mut damage = entity.get_mut::<Damage>().unwrap();
        let track = damage.armor.components.iter().position(|part| matches!(part.kind, armor::Kind::Track(_))).unwrap();
        damage.condition.health[track] = 0.0;
        (0..(4.0 * TICK_RATE) as usize).for_each(|_| app.update());
        let stop = place(&app, tank);
        (0..(6.0 * TICK_RATE) as usize).for_each(|_| app.update());
        assert!(place(&app, tank).distance(stop) < 0.1, "siguió andando sin oruga");
    }

    #[test]
    fn it_does_not_choose_a_way_through_an_obstacle() {
        let terrain = Terrain::default();
        let (from, to) = (Vec2::new(-34.0, -95.0), Vec2::new(-34.0, -60.0));
        assert!(clear_way(&terrain, from, to, &[]));
        assert!(!clear_way(&terrain, from, to, &[(Vec2::new(-33.0, -80.0), 3.0)]));
        assert!(clear_way(&terrain, from, to, &[(Vec2::new(-20.0, -80.0), 3.0)]));
    }

    /// Tres minutos de paseo por varios pueblos, de a cinco tanques distintos: nadie se queda trabado ni se mete en una casa.
    #[test]
    fn patrols_find_their_way_around_town() {
        let runs: Vec<_> = std::thread::scope(|scope| {
            let runs: Vec<_> = (0..4).map(|seed| scope.spawn(move || stroll(seed, 180.0))).collect();
            runs.into_iter().map(|run| run.join().unwrap()).collect()
        });
        for (seed, tanks) in runs.iter().enumerate() {
            println!("pueblo {seed}: metros recorridos y parada más larga de cada uno: {tanks:.0?}");
        }
        for tanks in &runs {
            for (travelled, longest_stop) in tanks {
                assert!(*travelled > 140.0, "casi no se movió: {travelled} m");
                assert!(*longest_stop < 16.0, "se quedó trabado {longest_stop} s");
            }
        }
    }

    /// Los choques que lastiman: joules por kilo, y contra qué.
    #[derive(Resource, Default)]
    struct Bumps(Vec<(f32, crate::weapons::projectile::Surface)>);

    fn count_bumps(mut crashes: MessageReader<Crash>, mut bumps: ResMut<Bumps>) {
        let hard = crashes.read().filter(|crash| crash.severity as f64 > armor::HARMLESS);
        bumps.0.extend(hard.map(|crash| (crash.severity, crash.against)));
    }

    /// Metros recorridos y la parada más larga de cada tanque.
    fn stroll(seed: u32, seconds: f64) -> Vec<(f32, f32)> {
        use map::{Climate, Land, Town};
        let mut app = field();
        let mut land = Land { climate: Climate::Countryside, ..Land::default() };
        land.reseed(seed);
        land.town = Some(Town { seed, turn: 20.0 * seed as f32, ..Town::default() });
        app.insert_resource(Terrain::new(&land)).insert_resource(Dice(seed as u64 + 9));
        let old: Vec<Entity> =
            app.world_mut().query_filtered::<Entity, With<crate::world::Scenery>>().iter(app.world()).collect();
        old.into_iter().for_each(|entity| _ = app.world_mut().despawn(entity));
        app.world_mut().run_schedule(crate::world::LayOut);
        app.add_message::<Crash>().init_resource::<crash::Recent>().init_resource::<Bumps>();
        app.add_systems(FixedPostUpdate, (crash::feel, count_bumps).chain().after(avian3d::prelude::PhysicsSystems::Last));
        let bodies = crate::town::solids(app.world().resource::<Terrain>());
        app.world_mut().spawn_batch(bodies);
        let starts: Vec<Vec2> = {
            let town = app.world().resource::<Terrain>().town().unwrap();
            [(0, 0.2), (1, 0.6), (3, 0.5), (6, 0.3), (8, 0.7)]
                .map(|(street, part)| {
                    let points = &town.streets[street].points;
                    points[(points.len() as f32 * part) as usize]
                })
                .into()
        };
        let tanks: Vec<_> = starts.iter().map(|&at| add_sherman(&mut app, at, 170.0)).collect();
        let place = |app: &App, tank: Entity| app.world().get::<Position>(tank).unwrap().0.xz();
        let mut notes: Vec<_> = starts.iter().map(|&at| (0.0f32, 0.0f32, at, 0.0f32)).collect();
        for step in 0..(seconds * TICK_RATE) as usize {
            app.update();
            if step % 60 != 0 {
                continue;
            }
            for (&tank, (travelled, longest, last, still)) in tanks.iter().zip(&mut notes) {
                let now = place(&app, tank);
                *travelled += now.distance(*last);
                *still = if now.distance(*last) > 0.15 { 0.0 } else { *still + 0.5 };
                *longest = longest.max(*still);
                if *still > 6.0 && (*still * 2.0) as i32 % 8 == 0 {
                    let patrol = app.world().get::<Patrol>(tank).unwrap();
                    let plan = match &patrol.plan {
                        Plan::Go { way, .. } => format!("va a {:.0?}, {} puntos", way.last(), way.len()),
                        plan => format!("{plan:?}"),
                    };
                    let room = app.world().resource::<Terrain>().town().unwrap().room(now);
                    println!("pueblo {seed}: quieto hace {still:.0} s en {now:.0}, lugar {room:.1}: {plan}");
                }
                *last = now;
                let up = app.world().get::<Rotation>(tank).unwrap().0 * Vec3::Y;
                let town = app.world().resource::<Terrain>().town().unwrap();
                if up.y < 0.88 || town.room(now) < 0.9 {
                    let near = tanks.iter().map(|&other| place(&app, other).distance(now)).filter(|&d| d > 0.0);
                    let patrol = app.world().get::<Patrol>(tank).unwrap();
                    panic!(
                        "pueblo {seed}, a los {:.0} s: se trepó o se metió en una casa en {now}. Lugar {:.1}, vertical {:.2}, otro tanque a {:.0} m, atascado {:.1} s, {:?}",
                        step as f64 / TICK_RATE,
                        town.room(now),
                        up.y,
                        near.fold(f32::INFINITY, f32::min),
                        patrol.stuck,
                        patrol.plan
                    );
                }
            }
        }
        let bumps = &app.world().resource::<Bumps>().0;
        println!("pueblo {seed}: choques que lastiman: {bumps:.1?}");
        // Cinco tanques, tres minutos: alguno puede pasar, pero que no se destrocen solos.
        assert!(bumps.len() <= 5 && bumps.iter().all(|bump| bump.0 < 12.0), "chocan demasiado: {bumps:.1?}");
        notes.into_iter().map(|(travelled, longest, ..)| (travelled, longest)).collect()
    }
}
