//! El vigía: qué ve cada tripulación enemiga y qué sabe del jugador. El comandante del jugador ve con las mismas reglas.
//!
//! Mira varios puntos del tanque desde la escotilla del comandante, así que un cerro, una roca, una chumbera o una carcasa lo tapan de
//! verdad. La sospecha crece de a poco: más rápido de cerca, de frente y a la vista. Con la sospecha llena, lo descubrió.

use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};
use map::{Crew, Model, smoothstep};

use crate::{
    controls::Player,
    damage::{Damage, Dying},
    physics::Layer,
    scatter::Shrubs,
    sky::Daylight,
    vehicle::{
        Tank, Turret,
        spec::{Reticle, TankSpec},
    },
    weapons::{Dice, Fired, Impact},
};

/// Segundos entre una mirada y la siguiente.
pub const GLANCE: f32 = 0.15;
/// Con esta sospecha, el artillero ya gira hacia lo que cree haber visto.
const UNEASY: f32 = 0.55;
/// Metros a los que un tiro que pega en el suelo pone en alerta.
const CLOSE_CALL: f32 = 30.0;
/// Metros a los que llega el aviso por radio. ESTIMADO.
const RADIO: f32 = 1200.0;
/// Segundos que se sigue notando un disparo, por el humo y la tierra que levanta.
pub const AFTERGLOW: f32 = 2.5;

/// Un enemigo que ya descubrió.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    /// Lo que se ve de él, o donde estaba la última vez.
    pub at: Vec3,
    pub velocity: Vec3,
    /// Segundos desde que lo descubrió y desde que no lo ve.
    pub since: f32,
    pub unseen: f32,
}

impl Contact {
    pub fn visible(&self) -> bool {
        self.unseen < 2.0 * GLANCE
    }
}

#[derive(Component)]
pub struct Lookout {
    pub crew: &'static Crew,
    /// Sospecha, de 0 a 1.
    pub awareness: f32,
    pub contact: Option<Contact>,
    /// Hacia dónde mira porque algo le llamó la atención, y por cuántos segundos más.
    cue: Option<(Vec3, f32)>,
    /// Le tiraron cerca y todavía no se corrió.
    pub under_fire: bool,
    /// Segundos hasta la próxima mirada.
    next: f32,
}

impl Lookout {
    pub fn new(crew: &'static Crew) -> Self {
        Self { crew, awareness: 0.0, contact: None, cue: None, under_fire: false, next: 0.0 }
    }

    pub fn cue(&self) -> Option<Vec3> {
        self.cue.map(|(at, _)| at)
    }

    /// Ya lo descubrió y tuvo tiempo de reaccionar.
    pub fn engaged(&self) -> Option<Contact> {
        self.contact.filter(|contact| contact.since >= self.crew.reaction)
    }

    /// Como si recién empezara a mirar.
    pub fn forget(&mut self) {
        (self.contact, self.cue, self.awareness) = (None, None, 0.0);
    }

    fn alert(&mut self, at: Vec3, awareness: f32) {
        self.cue = Some((at, self.crew.memory));
        self.awareness = self.awareness.max(awareness);
    }
}

/// Rayos entre dos puntos.
#[derive(SystemParam)]
pub struct Lines<'w, 's> {
    spatial: SpatialQuery<'w, 's>,
    colliders: Query<'w, 's, &'static ColliderOf>,
    shrubs: Option<Res<'w, Shrubs>>,
}

impl Lines<'_, '_> {
    /// Si no hay nada sólido en el medio, sin contar a esos dos tanques.
    pub fn free(&self, from: Vec3, to: Vec3, pair: [Entity; 2]) -> bool {
        let Ok((direction, length)) = Dir3::new_and_length(to - from) else { return true };
        let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Tank]);
        let counts = |collider: Entity| !pair.contains(&self.colliders.get(collider).map_or(collider, |body| body.body));
        self.spatial.cast_ray_predicate(from, direction, length, true, &filter, &counts).is_none()
    }

    /// Si se ve: ni lo sólido ni las chumberas lo tapan.
    pub fn sees(&self, from: Vec3, to: Vec3, pair: [Entity; 2]) -> bool {
        self.free(from, to, pair) && !self.shrubs.as_ref().is_some_and(|shrubs| shrubs.hide(from, to))
    }
}

/// Puntos de un tanque que se buscan, en sus ejes. El primero es el mejor para apuntar.
pub fn landmarks(spec: &TankSpec) -> [Vec3; 6] {
    let (width, _, length) = spec.inertia_box;
    let roof = Vec3::from(spec.turret.pivot);
    let hull = 0.62 * roof.y;
    [
        Vec3::Y * hull,
        roof + Vec3::Y * 0.3,
        Vec3::new(0.0, hull, -0.42 * length),
        Vec3::new(0.0, hull, 0.42 * length),
        Vec3::new(-0.42 * width, hull, 0.0),
        Vec3::new(0.42 * width, hull, 0.0),
    ]
}

/// Ojos del comandante: apenas arriba del techo de la torreta.
pub fn eyes(spec: &TankSpec, place: Transform) -> Vec3 {
    let roof = spec.turret.shape.profile.iter().map(|point| point.0).fold(0.0, f32::max);
    place.transform_point(Vec3::from(spec.turret.pivot) + Vec3::Y * (roof + 0.25))
}

/// Cuánto se ve de noche respecto del día, de 0 a 1. ESTIMADO.
pub fn light(daylight: &Daylight) -> f32 {
    let moon = daylight.moon.map_or(0.0, |moon| smoothstep(0.0, 0.3, moon.y)) * daylight.phase.glow();
    1.0 - daylight.night * (0.86 - 0.24 * moon)
}

/// Metros a los que se descubre a un tanque entero a la vista. `flash` es cuánto más se nota por haber disparado.
pub fn reach(crew: &Crew, target: Model, speed: f32, flash: f32, light: f32) -> f32 {
    crew.spots(target) * light * (1.0 + 0.6 * (speed / 6.0).min(1.0)) * (1.0 + flash)
}

/// Cuánto crece la sospecha por segundo. `seen` es la parte del tanque que se ve y `attention`, cuánto está mirando para ese lado.
pub fn suspicion(crew: &Crew, distance: f32, reach: f32, seen: f32, attention: f32) -> f32 {
    if distance > reach {
        return 0.0;
    }
    seen * attention / (crew.notice * (0.5 + 2.2 * (distance / reach).powi(2)))
}

/// Atención hacia una dirección, según el ángulo con la torreta: completa adelante, la del nivel de costado y atrás.
pub fn attention(crew: &Crew, angle: f32) -> f32 {
    1.0 + (crew.around - 1.0) * smoothstep(20.0_f32.to_radians(), 80.0_f32.to_radians(), angle)
}

type Prey<'a> = (Entity, &'a Tank, &'a Position, &'a Rotation, &'a LinearVelocity);

#[expect(clippy::too_many_arguments, clippy::type_complexity, reason = "sistema de Bevy")]
pub fn keep_watch(
    time: Res<Time>,
    daylight: Option<Res<Daylight>>,
    lines: Lines,
    mut dice: ResMut<Dice>,
    mut fired: MessageReader<Fired>,
    mut impacts: MessageReader<Impact>,
    mut flash: Local<f32>,
    player: Query<Prey, (With<Player>, Without<Dying>)>,
    mut crews: Query<(Entity, &mut Lookout, &Tank, &Turret, &Position, &Rotation, Option<&Damage>), Without<Dying>>,
) {
    let dt = time.delta_secs();
    let Ok((prey, Tank(target), at, rotation, velocity)) = player.single() else {
        // No queda nadie a quien tirarle.
        fired.clear();
        impacts.clear();
        for (_, mut lookout, ..) in &mut crews {
            lookout.forget();
        }
        return;
    };
    *flash = (*flash - dt / AFTERGLOW).max(0.0);
    for shot in fired.read().filter(|shot| shot.shooter == prey) {
        // El de un cañón de 2 cm se nota la mitad que uno de 75 mm.
        *flash = flash.max(0.8 * (shot.caliber / 0.02).sqrt());
    }
    let place = Transform::from_translation(at.0).with_rotation(rotation.0);
    let points = landmarks(target).map(|point| place.transform_point(point));
    let strikes: Vec<_> = impacts.read().filter(|impact| impact.shooter == prey).map(|i| (i.point, i.target)).collect();
    let light = daylight.map_or(1.0, |daylight| light(&daylight));

    for (tank, mut lookout, Tank(spec), turret, position, hull, damage) in &mut crews {
        let lookout = &mut *lookout;
        let crew = lookout.crew;
        if strikes.iter().any(|&(point, hit)| hit == Some(tank) || point.distance(position.0) < CLOSE_CALL) {
            // Sabe más o menos de dónde vino: cuanto mejor la tripulación, menos se equivoca.
            lookout.under_fire = true;
            let way = at.0 - position.0;
            let guess = Quat::from_rotation_y(dice.range(-1.0, 1.0) * 0.5 * (0.5 - crew.around)) * way;
            if lookout.contact.is_none() {
                lookout.alert(position.0 + guess, 0.35);
            }
        }
        if let Some(contact) = &mut lookout.contact {
            contact.since += dt;
            if contact.visible() {
                // Entre una mirada y la otra lo sigue con la vista.
                contact.at += contact.velocity * dt;
            }
            contact.unseen += dt;
        }
        lookout.cue = lookout.cue.map(|(at, left)| (at, left - dt)).filter(|&(_, left)| left > 0.0);
        lookout.next -= dt;
        if lookout.next > 0.0 {
            continue;
        }
        // No miran todos a la vez.
        let elapsed = GLANCE * dice.range(0.9, 1.1);
        lookout.next += elapsed;

        let eye = eyes(spec, Transform::from_translation(position.0).with_rotation(hull.0));
        let distance = eye.distance(points[0]);
        // La mira del Abrams ve el calor: la noche no le importa.
        let thermal = spec.turret.sight.as_ref().is_some_and(|sight| sight.reticle == Reticle::Laser);
        let blind = if damage.is_some_and(|damage| damage.condition.half_blind(&damage.armor)) { 0.6 } else { 1.0 };
        let mut reach = blind * reach(crew, target.model, velocity.0.length(), *flash, if thermal { 1.0 } else { light });
        if lookout.contact.is_some() {
            // No perder a uno que ya se vio es más fácil que encontrarlo.
            reach *= 1.5;
        }
        let visible = |point: &&Vec3| lines.sees(eye, **point, [tank, prey]);
        let seen: Vec<Vec3> = if distance > reach { Vec::new() } else { points.iter().filter(visible).copied().collect() };
        let Some(&best) = seen.first() else {
            if lookout.contact.is_none() {
                lookout.awareness = (lookout.awareness - elapsed / (0.5 * crew.memory)).max(0.0);
            } else if lookout.contact.is_some_and(|contact| contact.unseen > crew.memory) {
                (lookout.contact, lookout.awareness) = (None, 0.3);
            }
            continue;
        };
        if let Some(contact) = &mut lookout.contact {
            (contact.at, contact.velocity, contact.unseen) = (best, velocity.0, 0.0);
            continue;
        }
        let way = best - eye;
        let look = hull.0 * Quat::from_rotation_y(turret.yaw) * Vec3::NEG_Z;
        let expected = lookout.cue.is_some_and(|(at, _)| (at - eye).angle_between(way) < 0.5);
        let attention = if expected { 1.0 } else { attention(crew, look.angle_between(way)) };
        lookout.awareness += elapsed * suspicion(crew, distance, reach, seen.len() as f32 / points.len() as f32, attention);
        if lookout.awareness >= 1.0 {
            debug!("{} descubrió al jugador a {distance:.0} m", spec.name);
            lookout.awareness = 1.0;
            lookout.contact = Some(Contact { at: best, velocity: velocity.0, since: 0.0, unseen: 0.0 });
        } else if lookout.awareness > UNEASY {
            lookout.cue = Some((best, crew.memory));
        }
    }
}

/// El que lo ve les avisa a los demás, y miran para ese lado.
pub fn pass_the_word(mut crews: Query<(&mut Lookout, &Position), Without<Dying>>) {
    let reports: Vec<_> = crews
        .iter()
        .filter(|(lookout, _)| lookout.crew.radio)
        .filter_map(|(lookout, place)| Some((lookout.engaged().filter(Contact::visible)?.at, place.0)))
        .collect();
    for (mut lookout, place) in crews.iter_mut().filter(|(lookout, _)| lookout.crew.radio && lookout.contact.is_none()) {
        if let Some(&(at, _)) = reports.iter().find(|(_, from)| from.distance(place.0) < RADIO) {
            lookout.alert(at, 0.3);
        }
    }
}
