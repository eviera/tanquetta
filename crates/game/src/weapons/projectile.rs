//! Proyectiles en vuelo: avanzan con la balística real y barren el tramo recorrido para no atravesar nada.

use std::collections::VecDeque;

use avian3d::prelude::*;
use ballistics::{Environment, Kind, Round, Shot};
use bevy::{
    ecs::system::SystemParam,
    picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility},
    prelude::*,
};

use super::{Dice, Weather, effects::Mark};
use crate::{physics::Layer, scatter::Rock, tank::TankModel, vehicle::Tank};

/// Posiciones recientes que se guardan para dibujar la estela de la trazadora: una décima de segundo.
const TRAIL: usize = 12;
/// Segundos de vuelo después de los cuales se olvida el proyectil.
const MAX_FLIGHT: f64 = 12.0;

#[derive(Component)]
pub struct Projectile {
    pub shot: Shot,
    pub owner: Entity,
    pub trail: VecDeque<Vec3>,
    /// Hasta qué distancia brilla, en metros.
    pub tracer_range: Option<f32>,
    pub travelled: f32,
    pub caliber: f32,
    mass: f32,
    kind: Kind,
    /// Gramos de explosivo.
    explosive: f32,
    /// Segundos hasta autodestruirse.
    fuse: Option<f64>,
    bounces: u32,
}

impl Projectile {
    /// `chance`, entre 0 y 1, elige cuánto dura la espoleta dentro de su margen.
    pub fn new(owner: Entity, round: &Round, shot: Shot, tracer: bool, chance: f64) -> Self {
        Self {
            trail: VecDeque::from([shot.position.as_vec3()]),
            shot,
            owner,
            tracer_range: round.tracer_range.filter(|_| tracer).map(|range| range as f32),
            travelled: 0.0,
            caliber: round.caliber as f32,
            mass: round.mass as f32,
            kind: round.kind,
            explosive: round.explosive as f32,
            fuse: round.self_destruct.map(|(shortest, longest)| shortest + (longest - shortest) * chance),
            bounces: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Sand,
    Rock,
    Steel,
    /// Explotó en el aire.
    Air,
}

/// Un proyectil pegó en algo, o se autodestruyó.
#[derive(Message, Clone, Debug)]
pub struct Impact {
    pub point: Vec3,
    /// Hacia afuera de la superficie.
    pub normal: Vec3,
    /// Velocidad al llegar, en m/s.
    pub velocity: Vec3,
    pub surface: Surface,
    pub caliber: f32,
    /// Joules, sin contar el explosivo.
    pub energy: f32,
    pub explosive: f32,
    /// Velocidad con la que siguió, si rebotó.
    pub ricochet: Option<Vec3>,
    /// Pieza del modelo que recibió el golpe.
    pub part: Option<Entity>,
    /// Metros recorridos y segundos de vuelo.
    pub travelled: f32,
    pub time: f32,
}

pub struct Contact {
    pub point: Vec3,
    pub normal: Vec3,
    pub surface: Surface,
    pub part: Option<Entity>,
}

/// Busca contra qué choca un tramo de trayectoria.
#[derive(SystemParam)]
pub struct Scene<'w, 's> {
    spatial: SpatialQuery<'w, 's>,
    colliders: Query<'w, 's, &'static ColliderOf>,
    bodies: Query<'w, 's, (Has<Tank>, Has<TankModel>, Has<Rock>)>,
    parents: Query<'w, 's, &'static ChildOf>,
    marks: Query<'w, 's, (), With<Mark>>,
    meshes: MeshRayCast<'w, 's>,
}

impl Scene<'_, '_> {
    /// Primer choque entre `from` y `to`, sin contar al tanque `owner`. Con `exact`, en los tanques el punto sale del
    /// modelo que se ve y no de su forma de choque, que es más tosca.
    pub fn sweep(&mut self, from: Vec3, to: Vec3, owner: Entity, exact: bool) -> Option<Contact> {
        let (direction, length) = Dir3::new_and_length(to - from).ok()?;
        let mut skipped = vec![owner];
        loop {
            let body = |collider: Entity| self.colliders.get(collider).map_or(collider, |body| body.body);
            let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Tank]);
            let hit = self
                .spatial
                .cast_ray_predicate(from, direction, length, true, &filter, &|entity| !skipped.contains(&body(entity)))?;
            let body = body(hit.entity);
            let (tank, model, rock) = self.bodies.get(body).unwrap_or_default();
            let surface = if tank || model {
                Surface::Steel
            } else if rock {
                Surface::Rock
            } else {
                Surface::Sand
            };
            let facing = |normal: Vec3| match normal.try_normalize() {
                Some(normal) if normal.dot(*direction) < 0.0 => normal,
                Some(normal) => -normal,
                None => -*direction,
            };
            if !(exact && model) {
                let point = from + direction * hit.distance;
                return Some(Contact { point, normal: facing(hit.normal), surface, part: None });
            }
            let (parents, marks) = (&self.parents, &self.marks);
            let belongs = |entity: Entity| !marks.contains(entity) && parents.iter_ancestors(entity).any(|e| e == body);
            let settings = MeshRayCastSettings::default().with_visibility(RayCastVisibility::Any).with_filter(&belongs);
            match self.meshes.cast_ray(Ray3d::new(from, direction), &settings).first() {
                Some((part, hit)) if hit.distance <= length => {
                    return Some(Contact { point: hit.point, normal: facing(hit.normal), surface, part: Some(*part) });
                }
                // Pasó por un hueco que la forma de choque tapa: sigue de largo.
                _ => skipped.push(body),
            }
        }
    }

    /// Dónde va a pegar un tiro perfecto, sin dispersión. Si no pega en nada, por dónde pasa a `reach` metros.
    pub fn predict(&mut self, mut shot: Shot, environment: &Environment, owner: Entity, reach: f32) -> Vec3 {
        let muzzle = shot.position.as_vec3();
        let mut passing = None;
        while shot.time < MAX_FLIGHT / 2.0 {
            let from = shot.position.as_vec3();
            shot.advance(environment, 0.03);
            if let Some(contact) = self.sweep(from, shot.position.as_vec3(), owner, false) {
                return contact.point;
            }
            if passing.is_none() && muzzle.distance(shot.position.as_vec3()) >= reach {
                passing = Some(shot.position.as_vec3());
            }
        }
        passing.unwrap_or(shot.position.as_vec3())
    }
}

pub fn fly(
    mut commands: Commands,
    time: Res<Time>,
    weather: Res<Weather>,
    mut dice: ResMut<Dice>,
    mut scene: Scene,
    mut impacts: MessageWriter<Impact>,
    mut projectiles: Query<(Entity, &mut Projectile)>,
) {
    let dt = time.delta_secs_f64();
    for (entity, mut projectile) in &mut projectiles {
        let projectile = &mut *projectile;
        let from = projectile.shot.position.as_vec3();
        projectile.shot.advance(&weather.0, dt);
        let velocity = projectile.shot.velocity.as_vec3();
        let mut impact = Impact {
            point: projectile.shot.position.as_vec3(),
            normal: Vec3::Y,
            velocity,
            surface: Surface::Air,
            caliber: projectile.caliber,
            energy: 0.5 * projectile.mass * velocity.length_squared(),
            explosive: projectile.explosive,
            ricochet: None,
            part: None,
            travelled: projectile.travelled,
            time: projectile.shot.time as f32,
        };
        if let Some(contact) = scene.sweep(from, impact.point, projectile.owner, true) {
            impact.point = contact.point;
            impact.normal = contact.normal;
            impact.surface = contact.surface;
            impact.part = contact.part;
            if projectile.kind != Kind::Explosive && projectile.bounces < 3 {
                impact.ricochet = ricochet(velocity, contact.normal, contact.surface, dice.ball());
            }
        }
        let step = from.distance(impact.point);
        projectile.travelled += step;
        impact.travelled = projectile.travelled;
        impact.time -= (dt as f32) * (1.0 - step / (velocity.length() * dt as f32)).clamp(0.0, 1.0);
        projectile.trail.push_back(impact.point);
        if projectile.trail.len() > TRAIL {
            projectile.trail.pop_front();
        }
        match (impact.surface, impact.ricochet) {
            (Surface::Air, _) => {
                if projectile.fuse.is_some_and(|fuse| projectile.shot.time >= fuse) {
                    commands.entity(entity).despawn();
                    impacts.write(impact);
                } else if projectile.shot.time > MAX_FLIGHT {
                    commands.entity(entity).despawn();
                }
            }
            (_, Some(away)) => {
                projectile.bounces += 1;
                projectile.shot.position = (impact.point + impact.normal * 0.02).as_dvec3();
                projectile.shot.velocity = away.as_dvec3();
                impacts.write(impact);
            }
            (_, None) => {
                commands.entity(entity).despawn();
                impacts.write(impact);
            }
        }
    }
}

/// Velocidad después de rebotar, o `None` si se clava o se rompe. `chaos` es un vector al azar de largo 1 como máximo.
/// Los ángulos límite son ESTIMADOS; en el acero los reemplaza el cálculo de blindaje de la fase 4.
pub fn ricochet(velocity: Vec3, normal: Vec3, surface: Surface, chaos: Vec3) -> Option<Vec3> {
    // (ángulo máximo respecto de la superficie en grados, velocidad que conserva)
    let (limit, keeps) = match surface {
        Surface::Sand => (7.0, 0.45),
        Surface::Rock => (20.0, 0.40),
        Surface::Steel => (20.0, 0.60),
        Surface::Air => return None,
    };
    let into = -velocity.dot(normal);
    let speed = velocity.length();
    if into <= 0.0 || into > speed * f32::sin(f32::to_radians(limit)) {
        return None;
    }
    let mirrored = velocity + normal * into * 1.5;
    let away = (mirrored.normalize() + chaos * 0.07).normalize() * speed * keeps;
    let away = if away.dot(normal) > 0.0 { away } else { away - 2.0 * away.dot(normal) * normal };
    (away.length() > 60.0).then_some(away)
}
