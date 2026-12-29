//! Proyectiles en vuelo: avanzan con la balística real y barren el tramo recorrido para no atravesar nada.

use std::collections::VecDeque;

use armor::{Part, Penetrator, Report, Side, Verdict};
use avian3d::prelude::*;
use ballistics::{Environment, Kind, Round, Shot};
use bevy::{
    ecs::system::SystemParam,
    picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility},
    prelude::*,
};

use super::{Dice, Weather};
use crate::{
    damage::{Damage, marks::Mark, part_of, resolve},
    physics::Layer,
    scatter::Rock,
    tank::{Simplified, TankModel},
    town::Masonry,
    vehicle::{
        Tank, Turret,
        turret::{GunBody, TurretBody},
    },
};

/// Posiciones recientes que se guardan para dibujar la estela de la trazadora: una décima de segundo.
const TRAIL: usize = 12;
/// Segundos de vuelo después de los cuales se olvida el proyectil.
const MAX_FLIGHT: f64 = 12.0;

#[derive(Component)]
pub struct Projectile {
    pub shot: Shot,
    pub shooter: Entity,
    /// Tanque que no cuenta como blanco: el que disparó, hasta que el tiro rebota.
    pub owner: Option<Entity>,
    pub trail: VecDeque<Vec3>,
    /// Hasta qué distancia brilla, en metros.
    pub tracer_range: Option<f32>,
    pub travelled: f32,
    pub caliber: f32,
    mass: f32,
    kind: Kind,
    penetrator: Penetrator,
    /// Gramos de explosivo.
    explosive: f32,
    /// Segundos hasta autodestruirse.
    fuse: Option<f64>,
    bounces: u32,
}

impl Projectile {
    /// `chance`, entre 0 y 1, elige cuánto dura la espoleta dentro de su margen.
    pub fn new(owner: Entity, round: &Round, penetrator: Penetrator, shot: Shot, tracer: bool, chance: f64) -> Self {
        Self {
            trail: VecDeque::from([shot.position.as_vec3()]),
            shot,
            shooter: owner,
            owner: Some(owner),
            penetrator,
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
    /// Las paredes de un pueblo.
    Masonry,
    Steel,
    /// Explotó en el aire.
    Air,
}

/// Un proyectil pegó en algo, o se autodestruyó.
#[derive(Message, Clone, Debug)]
pub struct Impact {
    pub shooter: Entity,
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
    /// Tanque golpeado y qué le hizo.
    pub target: Option<Entity>,
    pub report: Option<Report>,
    /// Metros recorridos y segundos de vuelo.
    pub travelled: f32,
    pub time: f32,
}

pub struct Contact {
    pub point: Vec3,
    pub normal: Vec3,
    pub surface: Surface,
    pub part: Option<Entity>,
    pub body: Entity,
    collider: Entity,
}

/// Lo que se ve sobre un tanque y no frena nada: las marcas de tiros anteriores y las versiones para cuando está lejos.
type Decor = Or<(With<Mark>, With<Simplified>)>;

/// De qué es un cuerpo: tanque, carcasa, roca o pared. Lo demás es suelo.
type Matter = (Has<Tank>, Has<TankModel>, Has<Rock>, Has<Masonry>);

/// Busca contra qué choca un tramo de trayectoria.
#[derive(SystemParam)]
pub struct Scene<'w, 's> {
    spatial: SpatialQuery<'w, 's>,
    colliders: Query<'w, 's, &'static ColliderOf>,
    bodies: Query<'w, 's, Matter>,
    parents: Query<'w, 's, &'static ChildOf>,
    names: Query<'w, 's, &'static Name>,
    turrets: Query<'w, 's, (Has<TurretBody>, Has<GunBody>)>,
    decor: Query<'w, 's, (), Decor>,
    meshes: MeshRayCast<'w, 's>,
}

impl Scene<'_, '_> {
    /// Primer choque entre `from` y `to`, sin contar al tanque `owner`. Con `exact`, en los tanques el punto sale del
    /// modelo que se ve y no de su forma de choque, que es más tosca.
    pub fn sweep(&mut self, from: Vec3, to: Vec3, owner: Option<Entity>, exact: bool) -> Option<Contact> {
        let (direction, length) = Dir3::new_and_length(to - from).ok()?;
        let mut skipped = Vec::from_iter(owner);
        loop {
            let body = |collider: Entity| self.colliders.get(collider).map_or(collider, |body| body.body);
            let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Tank]);
            let hit = self
                .spatial
                .cast_ray_predicate(from, direction, length, true, &filter, &|entity| !skipped.contains(&body(entity)))?;
            let (body, collider) = (body(hit.entity), hit.entity);
            let (tank, model, rock, wall) = self.bodies.get(body).unwrap_or_default();
            let surface = if tank || model {
                Surface::Steel
            } else if rock {
                Surface::Rock
            } else if wall {
                Surface::Masonry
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
                return Some(Contact { point, normal: facing(hit.normal), surface, part: None, body, collider: hit.entity });
            }
            let (parents, decor) = (&self.parents, &self.decor);
            let belongs = |entity: Entity| !decor.contains(entity) && parents.iter_ancestors(entity).any(|e| e == body);
            let settings = MeshRayCastSettings::default().with_visibility(RayCastVisibility::Any).with_filter(&belongs);
            match self.meshes.cast_ray(Ray3d::new(from, direction), &settings).first() {
                Some((part, hit)) if hit.distance <= length => {
                    return Some(Contact {
                        point: hit.point,
                        normal: facing(hit.normal),
                        surface,
                        part: Some(*part),
                        body,
                        collider,
                    });
                }
                // Pasó por un hueco que la forma de choque tapa: sigue de largo.
                _ => skipped.push(body),
            }
        }
    }

    /// Qué parte del tanque recibió el golpe.
    fn part(&self, contact: &Contact) -> (Part, Option<Side>) {
        let named = contact.part.and_then(|part| {
            let pieces = std::iter::once(part).chain(self.parents.iter_ancestors(part));
            pieces.take_while(|&entity| entity != contact.body).find_map(|entity| part_of(self.names.get(entity).ok()?))
        });
        // Sin modelo, como en las pruebas, alcanza con la forma de choque.
        named.unwrap_or_else(|| match self.turrets.get(contact.collider) {
            Ok((true, _)) => (Part::Turret, None),
            Ok((_, true)) => (Part::Gun, None),
            _ => (Part::Hull, None),
        })
    }

    /// Orientación de la chapa alrededor del impacto. Promedia varios puntos para que un bulón o una costura del modelo no
    /// cambien el resultado.
    fn plate_normal(&mut self, contact: &Contact, velocity: Vec3) -> Vec3 {
        if contact.part.is_none() {
            return contact.normal;
        }
        let Ok(direction) = Dir3::new(velocity) else { return contact.normal };
        let (side, up) = direction.any_orthonormal_pair();
        let mut total = contact.normal;
        for offset in [side, -side, up, -up] {
            let from = contact.point + offset * 0.06 - *direction * 0.5;
            if let Some(near) = self.sweep_body(from, direction, 1.0, contact.body)
                && (near.0 - contact.point).dot(*direction).abs() < 0.12
            {
                total += near.1;
            }
        }
        total.normalize_or(contact.normal)
    }

    /// Primer punto del modelo de un tanque sobre un rayo, con su orientación.
    fn sweep_body(&mut self, from: Vec3, direction: Dir3, length: f32, body: Entity) -> Option<(Vec3, Vec3)> {
        let (parents, decor) = (&self.parents, &self.decor);
        let belongs = |entity: Entity| !decor.contains(entity) && parents.iter_ancestors(entity).any(|e| e == body);
        let settings = MeshRayCastSettings::default().with_visibility(RayCastVisibility::Any).with_filter(&belongs);
        let (_, hit) = self.meshes.cast_ray(Ray3d::new(from, direction), &settings).first()?;
        let normal = hit.normal.try_normalize()?;
        (hit.distance <= length).then_some((hit.point, if normal.dot(*direction) < 0.0 { normal } else { -normal }))
    }

    /// Dónde va a pegar un tiro perfecto, sin dispersión. Si no pega en nada, por dónde pasa a `reach` metros.
    pub fn predict(&mut self, mut shot: Shot, environment: &Environment, owner: Entity, reach: f32) -> Vec3 {
        let muzzle = shot.position.as_vec3();
        let mut passing = None;
        while shot.time < MAX_FLIGHT / 2.0 {
            let from = shot.position.as_vec3();
            shot.advance(environment, 0.03);
            if let Some(contact) = self.sweep(from, shot.position.as_vec3(), Some(owner), false) {
                return contact.point;
            }
            if passing.is_none() && muzzle.distance(shot.position.as_vec3()) >= reach {
                passing = Some(shot.position.as_vec3());
            }
        }
        passing.unwrap_or(shot.position.as_vec3())
    }
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
pub fn fly(
    mut commands: Commands,
    time: Res<Time>,
    weather: Res<Weather>,
    mut dice: ResMut<Dice>,
    mut scene: Scene,
    mut impacts: MessageWriter<Impact>,
    mut projectiles: Query<(Entity, &mut Projectile)>,
    armored: Query<(&Damage, &Turret, &Tank, &GlobalTransform)>,
) {
    let dt = time.delta_secs_f64();
    for (entity, mut projectile) in &mut projectiles {
        let projectile = &mut *projectile;
        let from = projectile.shot.position.as_vec3();
        projectile.shot.advance(&weather.0, dt);
        let velocity = projectile.shot.velocity.as_vec3();
        let mut impact = Impact {
            shooter: projectile.shooter,
            point: projectile.shot.position.as_vec3(),
            normal: Vec3::Y,
            velocity,
            surface: Surface::Air,
            caliber: projectile.caliber,
            energy: 0.5 * projectile.mass * velocity.length_squared(),
            explosive: projectile.explosive,
            ricochet: None,
            part: None,
            target: None,
            report: None,
            travelled: projectile.travelled,
            time: projectile.shot.time as f32,
        };
        if let Some(contact) = scene.sweep(from, impact.point, projectile.owner, true) {
            impact.point = contact.point;
            impact.normal = contact.normal;
            impact.surface = contact.surface;
            impact.part = contact.part;
            if let Ok((damage, turret, Tank(spec), place)) = armored.get(contact.body) {
                let normal = scene.plate_normal(&contact, velocity);
                let pivot = spec.turret.pivot.into();
                let part = scene.part(&contact);
                let penetrator = &projectile.penetrator;
                let report = resolve(damage, turret, pivot, place, part, penetrator, contact.point, normal, velocity, &mut dice);
                if report.verdict == Verdict::Ricochet && projectile.bounces < 3 {
                    impact.ricochet = Some(deflect(velocity, contact.normal, 0.6, dice.ball()));
                }
                impact.target = Some(contact.body);
                impact.report = Some(report);
            } else if !projectile.kind.explodes() && projectile.bounces < 3 {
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
                projectile.owner = None;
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
/// Los ángulos límite son ESTIMADOS. Los tanques con blindaje no pasan por acá: los resuelve `armor`.
pub fn ricochet(velocity: Vec3, normal: Vec3, surface: Surface, chaos: Vec3) -> Option<Vec3> {
    // (ángulo máximo respecto de la superficie en grados, velocidad que conserva)
    let (limit, keeps) = match surface {
        Surface::Sand => (7.0, 0.45),
        Surface::Rock => (20.0, 0.40),
        Surface::Masonry => (14.0, 0.35),
        Surface::Steel => (20.0, 0.60),
        Surface::Air => return None,
    };
    let into = -velocity.dot(normal);
    let speed = velocity.length();
    if into <= 0.0 || into > speed * f32::sin(f32::to_radians(limit)) {
        return None;
    }
    Some(deflect(velocity, normal, keeps, chaos)).filter(|away| away.length() > 60.0)
}

/// Desvía una velocidad contra una superficie y conserva una fracción `keeps`.
fn deflect(velocity: Vec3, normal: Vec3, keeps: f32, chaos: Vec3) -> Vec3 {
    let mirrored = velocity - normal * velocity.dot(normal) * 1.5;
    let away = (mirrored.normalize_or(normal) + chaos * 0.07).normalize() * velocity.length() * keeps;
    if away.dot(normal) > 0.0 { away } else { away - 2.0 * away.dot(normal) * normal }
}
