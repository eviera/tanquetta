//! Conductor de los tanques móviles: pasean por su zona sin reaccionar al jugador.
//!
//! Eligen al azar un punto de su zona al que se llegue derecho, sin rocas, cuestas fuertes ni otros tanques en el medio, van
//! a una velocidad que cambia en cada tramo y a veces se detienen un rato. Manejan con los mismos pedidos que el jugador, así
//! que se mueven con la misma física. Una oruga cortada, el motor roto o el conductor herido los dejan quietos.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    damage::{Damage, Dying},
    physics::GRAVITY,
    scatter::Rock,
    tank::TankModel,
    terrain::Terrain,
    vehicle::{
        Driver, Turret, VehicleState, dynamics,
        turret::{angle_difference, wrap_angle},
    },
    weapons::Dice,
};

/// Distancia de cada tramo, en metros.
const LEG: (f32, f32) = (22.0, 75.0);
/// Pendiente máxima de un tramo, como fracción de la gravedad que tira hacia atrás (unos 14°).
const STEEPEST: f32 = 0.24 * GRAVITY;
/// Lugar libre que necesita a cada lado de su camino, en metros.
const MARGIN: f32 = 2.4;
/// Separación con otros tanques, de centro a centro.
const BERTH: f32 = 9.0;
/// Las piedras más bajas que esto pasan por debajo.
const LOW: f32 = 0.35;

pub struct AiPlugin;

impl Plugin for AiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dice>().add_systems(FixedUpdate, patrol.before(dynamics::drive_tanks));
    }
}

/// Zona que recorre un tanque.
#[derive(Component)]
pub struct Patrol {
    home: Vec2,
    radius: f32,
    plan: Plan,
    /// Segundos que lleva con el plan actual, y pidiendo avanzar sin moverse.
    clock: f32,
    stuck: f32,
}

#[derive(Clone, Copy, Debug)]
enum Plan {
    /// Quieto, por estos segundos.
    Rest(f32),
    Go {
        goal: Vec2,
        pace: f32,
    },
    /// Marcha atrás para despegarse de algo, doblando hacia un lado.
    BackOff(f32),
}

impl Patrol {
    pub fn new(home: Vec2, radius: f32) -> Self {
        Self { home, radius, plan: Plan::Rest(2.0), clock: 0.0, stuck: 0.0 }
    }

    fn change(&mut self, plan: Plan) {
        (self.plan, self.clock, self.stuck) = (plan, 0.0, 0.0);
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
        && obstacles.iter().all(|&(center, radius)| {
            // Si ya está al lado de algo, alcanza con no acercarse más.
            distance_to_segment(center, from, to) > radius.min(center.distance(from) - 0.3)
        })
}

fn choose_goal(patrol: &Patrol, terrain: &Terrain, from: Vec2, obstacles: &[Obstacle], dice: &mut Dice) -> Option<Vec2> {
    (0..24).find_map(|_| {
        // La raíz reparte los puntos parejos en el círculo, en vez de amontonarlos en el centro.
        let reach = patrol.radius * dice.range(0.0, 1.0).sqrt();
        let goal = patrol.home + Vec2::from_angle(dice.range(0.0, std::f32::consts::TAU)) * reach;
        let far = (LEG.0..LEG.1).contains(&from.distance(goal));
        (far && clear_way(terrain, from, goal, obstacles)).then_some(goal)
    })
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn patrol(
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
    )>,
) {
    let dt = time.delta_secs();
    for (tank, mut patrol, mut driver, mut turret, state, position, rotation, damage, dying) in &mut tanks {
        if dying || damage.is_some_and(|damage| !damage.condition.can_drive(&damage.armor)) {
            // Frena, no se deja llevar.
            let speed = state.motion.speed;
            let throttle = if speed.abs() > 0.4 { -0.05 * speed.signum() } else { 0.0 };
            *driver = Driver { throttle, steer: 0.0 };
            turret.target = None;
            continue;
        }
        patrol.clock += dt;
        let here = position.0.xz();
        let ahead = (rotation.0 * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y);
        let tanks_around =
            || others.iter().filter(|(other, _)| *other != tank).map(|(_, place)| (place.0.xz(), BERTH)).collect::<Vec<_>>();

        *driver = match patrol.plan {
            Plan::Rest(seconds) => {
                if patrol.clock > seconds {
                    let mut obstacles = tanks_around();
                    obstacles.extend(rocks.iter().filter_map(|rock| {
                        let (center, half) = (rock.center().xz(), (rock.max - rock.min).xz() * 0.5);
                        let near = center.distance(patrol.home) < patrol.radius + LEG.1;
                        (near && rock.max.y - terrain.height(center.x, center.y) > LOW)
                            .then(|| (center, half.max_element() + MARGIN))
                    }));
                    match choose_goal(&patrol, &terrain, here, &obstacles, &mut dice) {
                        Some(goal) => {
                            // Mira hacia donde va, más o menos.
                            let glance = Vec2::from_angle(dice.range(-0.6, 0.6)).rotate((goal - here).normalize());
                            turret.target = Some(position.0 + Vec3::new(glance.x, 0.03, glance.y) * 2000.0);
                            patrol.change(Plan::Go { goal, pace: dice.range(0.45, 0.95) });
                        }
                        // Encerrado: retrocede un poco y prueba de nuevo.
                        None => patrol.change(Plan::BackOff(dice.range(-1.0, 1.0).signum())),
                    }
                }
                Driver::default()
            }
            Plan::Go { goal, pace } => {
                let way = goal - here;
                // Si alguien se cruzó, frena y busca otro camino.
                let blocked = tanks_around()
                    .iter()
                    .any(|&(center, berth)| (center - here).dot(ahead) > 0.0 && center.distance(here) < berth + 5.0);
                patrol.stuck = if state.motion.speed.abs() < 0.3 { patrol.stuck + dt } else { 0.0 };
                if way.length() < 4.0 || blocked {
                    let pause = if dice.range(0.0, 1.0) < 0.4 { 0.3 } else { dice.range(2.0, 8.0) };
                    patrol.change(Plan::Rest(pause));
                    Driver::default()
                } else if patrol.stuck > 5.0 {
                    patrol.change(Plan::BackOff(dice.range(-1.0, 1.0).signum()));
                    Driver::default()
                } else {
                    let heading = |v: Vec2| f32::atan2(v.x, -v.y);
                    let error = angle_difference(heading(way), heading(ahead));
                    // Primero apunta el casco, después acelera; al llegar afloja.
                    let aligned = (1.0 - wrap_angle(error).abs() / 0.8).clamp(0.0, 1.0);
                    let arriving = (way.length() / 14.0).clamp(0.3, 1.0);
                    Driver { throttle: pace * aligned * arriving, steer: (error * 1.8).clamp(-1.0, 1.0) }
                }
            }
            Plan::BackOff(side) => {
                if patrol.clock > 3.0 {
                    patrol.change(Plan::Rest(0.5));
                }
                Driver { throttle: -0.8, steer: side * 0.5 }
            }
        };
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
}
