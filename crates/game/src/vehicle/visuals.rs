//! Piezas móviles del modelo: eslabones, ruedas, torreta y cañón siguen a la simulación.

use bevy::prelude::*;

use super::{
    Fitness,
    dynamics::{Tank, TrackState, VehicleState},
    turret::Turret,
};
use crate::{
    damage::{
        TankHit,
        faults::{Fault, FaultNews},
    },
    physics::TICK_RATE,
};

pub struct VehicleVisualsPlugin;

impl Plugin for VehicleVisualsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (collect_parts, break_tracks, mend_tracks, animate_running_gear, animate_turret).chain());
    }
}

/// Entidades del modelo que se mueven, por lado (0 izquierda, 1 derecha).
#[derive(Component)]
struct RunningGear {
    sides: [Side; 2],
    turret: Option<Entity>,
    gun: Option<Entity>,
}

#[derive(Default)]
struct Side {
    /// (entidad, posición en reposo)
    wheels: Vec<(Entity, Vec3)>,
    sprocket: Option<Entity>,
    idler: Option<Entity>,
    links: Vec<Entity>,
    path: TrackPath,
    /// Último estado dibujado, para no mover lo que está quieto.
    drawn: Option<(f32, Vec<f32>)>,
    /// Lo que giraron las ruedas sin arrastrar la oruga, porque estaba cortada.
    slipped: f32,
}

/// Recorrido cerrado de la oruga en reposo, en el plano (y, z) del tanque.
#[derive(Default)]
struct TrackPath {
    x: f32,
    points: Vec<Vec2>,
    /// Distancia acumulada hasta cada punto.
    distances: Vec<f32>,
    length: f32,
    /// 1 si el recorrido va hacia atrás por abajo, como los eslabones al avanzar; −1 si va al revés.
    direction: f32,
    /// Cuánto sigue cada punto a cada rueda: (rueda anterior, siguiente, mezcla, peso).
    follow: Vec<(Option<usize>, Option<usize>, f32, f32)>,
}

impl TrackPath {
    /// `links` son las posiciones de los eslabones en orden; `wheels`, las z de las ruedas de adelante hacia atrás.
    fn new(links: &[Vec3], wheels: &[f32], wheel_height: f32) -> Self {
        let points: Vec<Vec2> = links.iter().map(|p| Vec2::new(p.y, p.z)).collect();
        let mut distances = Vec::with_capacity(points.len());
        let mut length = 0.0;
        for (i, point) in points.iter().enumerate() {
            distances.push(length);
            length += point.distance(points[(i + 1) % points.len()]);
        }
        let ground = points.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        let follow = points
            .iter()
            .map(|p| {
                // Solo el tramo de abajo acompaña a las ruedas.
                let weight = (1.0 - (p.x - ground) / wheel_height).clamp(0.0, 1.0);
                let next = wheels.iter().position(|&z| z > p.y);
                let (before, after) = match next {
                    Some(0) => (None, Some(0)),
                    Some(i) => (Some(i - 1), Some(i)),
                    None => (wheels.len().checked_sub(1), None),
                };
                let mix = match (before, after) {
                    (Some(a), Some(b)) => (p.y - wheels[a]) / (wheels[b] - wheels[a]),
                    (None, _) => 1.0,
                    _ => 0.0,
                };
                (before, after, mix, weight)
            })
            .collect();
        let direction = if points.len() > 1 { (points[1].y - points[0].y).signum() } else { 1.0 };
        Self { x: links.first().map_or(0.0, |p| p.x), points, distances, length, direction, follow }
    }

    /// Puntos del recorrido con las ruedas en su posición actual.
    fn deformed(&self, lift: &[f32]) -> Vec<Vec2> {
        let at = |wheel: Option<usize>| wheel.and_then(|i| lift.get(i)).copied();
        self.points
            .iter()
            .zip(&self.follow)
            .map(|(point, &(before, after, mix, weight))| {
                let (a, b) = (at(before), at(after));
                let lift = a.or(b).unwrap_or(0.0).lerp(b.or(a).unwrap_or(0.0), mix);
                *point + Vec2::X * lift * weight
            })
            .collect()
    }

    fn sample(&self, points: &[Vec2], distance: f32) -> Vec2 {
        let distance = distance.rem_euclid(self.length);
        let i = self.distances.partition_point(|&d| d <= distance).saturating_sub(1);
        let end = self.distances.get(i + 1).copied().unwrap_or(self.length);
        let t = (distance - self.distances[i]) / (end - self.distances[i]).max(1e-6);
        points[i].lerp(points[(i + 1) % points.len()], t)
    }

    fn link_transform(&self, points: &[Vec2], distance: f32, pitch: f32) -> Transform {
        let center = self.sample(points, distance);
        let tangent = self.sample(points, distance + pitch * 0.5) - self.sample(points, distance - pitch * 0.5);
        // El eslabón se modeló con −Z hacia donde sigue el recorrido.
        let angle = f32::atan2(tangent.x, -tangent.y);
        Transform::from_xyz(self.x, center.x, center.y).with_rotation(Quat::from_rotation_x(angle))
    }
}

/// Busca las piezas cuando aparece el modelo.
fn collect_parts(
    mut commands: Commands,
    tanks: Query<(Entity, &Tank), Without<RunningGear>>,
    children: Query<&Children>,
    parts: Query<(&Name, &Transform)>,
) {
    for (tank, Tank(spec)) in &tanks {
        let mut found: Vec<(&str, Entity, Vec3)> = children
            .iter_descendants(tank)
            .filter_map(|entity| parts.get(entity).ok().map(|(name, transform)| (name.as_str(), entity, transform.translation)))
            .collect();
        // Bevy también nombra las mallas de cada pieza, como «pieza.material».
        found.retain(|part| !part.0.contains('.'));
        if !found.iter().any(|part| part.0 == "Hull") {
            continue;
        }
        found.sort_by_key(|part| part.0);
        let single = |name: &str| found.iter().find(|part| part.0 == name).map(|part| part.1);
        let group = |prefix: String| found.iter().filter(move |part| part.0.starts_with(&prefix));
        let sides = ["L", "R"].map(|side| {
            let links: Vec<Vec3> = group(format!("Link_{side}_")).map(|part| part.2).collect();
            Side {
                wheels: group(format!("Wheel_{side}")).map(|part| (part.1, part.2)).collect(),
                sprocket: single(&format!("Sprocket_{side}")),
                idler: single(&format!("Idler_{side}")),
                path: TrackPath::new(&links, &spec.track.wheels_z, spec.track.wheel_radius),
                links: group(format!("Link_{side}_")).map(|part| part.1).collect(),
                drawn: None,
                slipped: 0.0,
            }
        });
        commands.entity(tank).insert(RunningGear { sides, turret: single("Turret"), gun: single("Gun") });
    }
}

/// Donde se corta una oruga faltan eslabones.
fn break_tracks(mut commands: Commands, mut hits: MessageReader<TankHit>, tanks: Query<&RunningGear>, links: Query<&Transform>) {
    for hit in hits.read() {
        let (Some((side, at)), Ok(gear)) = (hit.broken_track, tanks.get(hit.tank)) else { continue };
        let side = &gear.sides[(side == armor::Side::Right) as usize];
        let distance = |link: &Entity| links.get(*link).map_or(f32::MAX, |place| place.translation.yz().distance(at.yz()));
        let mut near: Vec<(f32, Entity)> = side.links.iter().map(|link| (distance(link), *link)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, link) in near.into_iter().take(9) {
            commands.entity(link).insert(Visibility::Hidden);
        }
    }
}

/// Al repararla vuelven los eslabones que faltaban.
fn mend_tracks(mut commands: Commands, mut news: MessageReader<FaultNews>, tanks: Query<&RunningGear>) {
    for news in news.read().filter(|news| news.fixed) {
        let (Fault::Track(side), Ok(gear)) = (news.fault, tanks.get(news.tank)) else { continue };
        for &link in &gear.sides[(side == armor::Side::Right) as usize].links {
            commands.entity(link).insert(Visibility::Inherited);
        }
    }
}

fn animate_running_gear(
    time: Res<Time<Fixed>>,
    mut tanks: Query<(&Tank, &VehicleState, &Fitness, &mut RunningGear)>,
    mut transforms: Query<&mut Transform>,
) {
    let ahead = time.overstep_fraction() / TICK_RATE as f32;
    for (Tank(spec), state, fitness, mut gear) in &mut tanks {
        for ((side, track), whole) in gear.sides.iter_mut().zip(&state.tracks).zip(fitness.tracks) {
            let TrackState { speed, travel, wheel_lift, .. } = track;
            let travel = travel + speed * ahead;
            if let Some((drawn, lifts)) = &side.drawn
                && (drawn - travel).abs() < 2e-4
                && lifts.iter().zip(wheel_lift).all(|(a, b)| (a - b).abs() < 2e-4)
            {
                continue;
            }
            if let Some((drawn, _)) = side.drawn.as_ref().filter(|_| !whole) {
                side.slipped += travel - drawn;
            }
            for (i, (entity, rest)) in side.wheels.iter().enumerate() {
                if let Ok(mut transform) = transforms.get_mut(*entity) {
                    transform.translation = *rest + Vec3::Y * wheel_lift.get(i).copied().unwrap_or(0.0);
                    transform.rotation = Quat::from_rotation_x(-travel / spec.track.wheel_radius);
                }
            }
            for (entity, radius) in [(side.sprocket, spec.track.sprocket.3), (side.idler, spec.track.idler.3)] {
                if let Some(mut transform) = entity.and_then(|entity| transforms.get_mut(entity).ok()) {
                    transform.rotation = Quat::from_rotation_x(-travel / radius);
                }
            }
            let path = &side.path;
            let points = path.deformed(wheel_lift);
            let pitch = path.length / side.links.len().max(1) as f32;
            for (i, link) in side.links.iter().enumerate() {
                if let Ok(mut transform) = transforms.get_mut(*link) {
                    *transform = path.link_transform(&points, i as f32 * pitch + (travel - side.slipped) * path.direction, pitch);
                }
            }
            side.drawn = Some((travel, wheel_lift.clone()));
        }
    }
}

fn animate_turret(
    time: Res<Time<Fixed>>,
    tanks: Query<(&Turret, &RunningGear), With<Tank>>,
    mut transforms: Query<&mut Transform>,
) {
    for (turret, gear) in &tanks {
        let turret = turret.between_steps(time.overstep_fraction());
        if let Some(mut transform) = gear.turret.and_then(|entity| transforms.get_mut(entity).ok()) {
            transform.rotation = Quat::from_rotation_y(turret.yaw);
        }
        if let Some(mut transform) = gear.gun.and_then(|entity| transforms.get_mut(entity).ok()) {
            transform.rotation = Quat::from_rotation_x(turret.pitch);
        }
    }
}
