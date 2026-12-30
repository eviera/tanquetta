//! Daño de los tanques: qué hace cada impacto, marcas, fuego, explosiones y barra de integridad.

pub mod bar;
pub mod chart;
pub mod crash;
pub mod fate;
pub mod faults;
pub mod hitcam;
pub mod marks;

use std::sync::Arc;

use armor::{Armor, Condition, Event, Fate, Hit, Kind, Part, Penetrator, Report, Side, Verdict, strike};
use avian3d::prelude::PhysicsSystems;
use bevy::prelude::*;
use map::{Model, Unit};

use crate::{
    controls::Player,
    lang::{Lang, Pair},
    vehicle::Turret,
    weapons::{Dice, Impact, projectile},
};
pub use fate::Dying;

pub struct DamagePlugin;

impl Plugin for DamagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Lang>()
            .add_message::<TankHit>()
            .add_message::<Pierced>()
            .add_message::<faults::FaultNews>()
            .add_message::<crash::Crash>()
            .init_resource::<crash::Recent>()
            // Después de mover los cuerpos: ahí se sabe a qué velocidad se tocaron.
            .add_systems(FixedPostUpdate, (crash::feel, crash::hurt).chain().after(PhysicsSystems::Last))
            .add_systems(FixedUpdate, (apply, burn, faults::tend).chain().after(projectile::fly));
    }
}

/// Blindaje y estado de un tanque.
#[derive(Component)]
pub struct Damage {
    pub armor: Arc<Armor>,
    pub condition: Condition,
}

impl Damage {
    #[cfg(test)]
    pub fn new(armor: Arc<Armor>) -> Self {
        Self { condition: Condition::new(&armor), armor }
    }

    /// Con el daño y la munición que ese tanque trae en el mapa.
    pub fn of(unit: &Unit) -> Self {
        let armor = armor_of(unit.model);
        let armor = if unit.shells() == 0 { armor.without_ammunition() } else { armor };
        // Los que ya son una carcasa no pasan por acá.
        let damage = unit.damage.min(95.0) as f64 / 100.0;
        Self { condition: Condition::worn(&armor, damage), armor: Arc::new(armor) }
    }

    /// El motor todavía anda. La rejilla y lo demás que va por fuera no lo detiene.
    pub fn engine_runs(&self) -> bool {
        let mut parts = self.armor.components.iter().zip(&self.condition.health);
        parts.all(|(part, &health)| part.kind != Kind::Engine || part.exposed || health > 0.0)
    }
}

fn armor_of(model: Model) -> Armor {
    match model {
        Model::PanzerII => Armor::panzer_ii(),
        Model::Tiger => Armor::tiger(),
        Model::Sherman => Armor::sherman(),
        Model::Abrams => Armor::m1a2(),
    }
}

/// Un tanque recibió un impacto.
#[derive(Message)]
pub struct TankHit {
    pub tank: Entity,
    /// Resumen para mostrar.
    pub text: String,
    /// Oruga que se cortó y dónde, en los ejes del tanque.
    pub broken_track: Option<(Side, Vec3)>,
}

/// Un tiro del jugador pasó el blindaje de un enemigo.
#[derive(Message)]
pub struct Pierced {
    pub tank: Entity,
    pub report: Report,
    /// Dónde pegó y hacia dónde iba, en los ejes del tanque.
    pub point: Vec3,
    pub direction: Vec3,
    /// Metros que recorrió el proyectil.
    pub travelled: f32,
    /// Estado de cada pieza, de 0 a 1, antes y después.
    pub before: Vec<f32>,
    pub after: Vec<f32>,
    /// Cómo terminó el tanque, si fue el tiro final.
    pub ending: Option<&'static str>,
}

/// Lee el nombre de una pieza del modelo: `Hull`, `Turret`, `Gun`, `Wheel_L3`, `Track_R`…
pub fn part_of(name: &str) -> Option<(Part, Option<Side>)> {
    let (kind, rest) = name.split_once('_').unwrap_or((name, ""));
    let side = match rest.chars().next() {
        Some('L') => Some(Side::Left),
        Some('R') => Some(Side::Right),
        _ => None,
    };
    let part = match kind {
        "Hull" => Part::Hull,
        "Turret" => Part::Turret,
        "Gun" => Part::Gun,
        "Track" | "Link" => Part::Track,
        "Wheel" | "Sprocket" | "Idler" => Part::Wheel,
        _ => return None,
    };
    Some((part, side))
}

/// Calcula qué hace un proyectil al pegarle a un tanque ubicado en `place`.
#[expect(clippy::too_many_arguments, reason = "datos de un impacto")]
pub fn resolve(
    damage: &Damage,
    turret: &Turret,
    pivot: Vec3,
    place: &GlobalTransform,
    part: (Part, Option<Side>),
    penetrator: &Penetrator,
    point: Vec3,
    normal: Vec3,
    velocity: Vec3,
    dice: &mut Dice,
) -> Report {
    let inverse = place.affine().inverse();
    let hit = Hit {
        part: part.0,
        side: part.1,
        point: inverse.transform_point3(point).as_dvec3(),
        direction: inverse.transform_vector3(velocity).normalize().as_dvec3(),
        normal: inverse.transform_vector3(normal).normalize().as_dvec3(),
        speed: velocity.length() as f64,
        turret: armor::Turret { pivot: pivot.as_dvec3(), yaw: turret.yaw as f64 },
    };
    strike(&damage.armor, penetrator, &hit, &mut || dice.roll())
}

/// Aplica los impactos al tanque que los recibió.
#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn apply(
    mut commands: Commands,
    mut impacts: MessageReader<Impact>,
    mut hits: MessageWriter<TankHit>,
    mut pierced: MessageWriter<Pierced>,
    mut dice: ResMut<Dice>,
    lang: Res<Lang>,
    mut tanks: Query<(&mut Damage, &GlobalTransform)>,
    players: Query<(), With<Player>>,
) {
    for impact in impacts.read() {
        let (Some(tank), Some(report)) = (impact.target, &impact.report) else { continue };
        let Ok((mut damage, place)) = tanks.get_mut(tank) else { continue };
        if damage.condition.fate.is_some() {
            continue;
        }
        let armor = damage.armor.clone();
        let state = |damage: &Damage| damage.condition.health.iter().map(|&health| health as f32).collect::<Vec<_>>();
        let before = state(&damage);
        let mut ending = None;
        let events = damage.condition.take(&armor, report, &mut || dice.roll());
        let mut text = describe(report, *lang);
        let mut broken_track = None;
        for event in events {
            match event {
                Event::Broken(i) => {
                    let component = &armor.components[i];
                    text = format!("{}: {}", lang.of(broken_label(component.kind)), lang.part(&component.name));
                    if let Kind::Track(side) = component.kind {
                        broken_track = Some((side, place.affine().inverse().transform_point3(impact.point)));
                    }
                }
                Event::Fire => {
                    let label = lang.of(("On fire", "Se incendió"));
                    text = label.into();
                    ending = Some(label);
                }
                Event::Doomed(fate) => {
                    let label = lang.of(fate_label(fate));
                    text = label.into();
                    ending = Some(label);
                    commands.entity(tank).insert(Dying::new(fate));
                }
                Event::Venting => text = lang.of(("Ammunition venting", "Arde la munición, hacia afuera")).into(),
                Event::Extinguished => {}
            }
        }
        hits.write(TankHit { tank, text, broken_track });
        // Atravesar una oruga no es entrar al tanque.
        if players.contains(impact.shooter)
            && !players.contains(tank)
            && report.verdict == Verdict::Penetrated
            && !report.running_gear
        {
            let inverse = place.affine().inverse();
            pierced.write(Pierced {
                tank,
                report: report.clone(),
                point: inverse.transform_point3(impact.point),
                direction: inverse.transform_vector3(impact.velocity).normalize_or(Vec3::NEG_Z),
                travelled: impact.travelled,
                before,
                after: state(&damage),
                ending,
            });
        }
    }
}

/// El fuego avanza solo.
fn burn(
    mut commands: Commands,
    time: Res<Time>,
    lang: Res<Lang>,
    mut dice: ResMut<Dice>,
    mut hits: MessageWriter<TankHit>,
    mut tanks: Query<(Entity, &mut Damage)>,
) {
    for (tank, mut damage) in &mut tanks {
        if !damage.condition.on_fire() && damage.condition.venting() == 0.0 {
            continue;
        }
        let event = damage.condition.burn(time.delta_secs_f64(), &mut || dice.roll());
        let text = match event {
            Some(Event::Doomed(fate)) => {
                commands.entity(tank).insert(Dying::new(fate));
                lang.of(fate_label(fate))
            }
            Some(Event::Extinguished) => lang.of(("Fire put out", "Apagaron el incendio")),
            _ => continue,
        };
        hits.write(TankHit { tank, text: text.into(), broken_track: None });
    }
}

fn describe(report: &Report, lang: Lang) -> String {
    let verdict = lang.of(match report.verdict {
        Verdict::Ricochet => ("Ricochet", "Rebotó"),
        Verdict::Stopped | Verdict::Burst => ("No penetration", "No perforó"),
        Verdict::Partial => ("Almost through", "Casi perfora"),
        Verdict::Penetrated => ("Penetrated", "Perforó"),
    });
    format!("{verdict}: {}, {:.0} mm", lang.part(&report.plate), report.thickness)
}

fn broken_label(kind: Kind) -> Pair {
    match kind {
        Kind::Crew => ("Casualty", "Baja"),
        Kind::Track(_) => ("Track broken", "Oruga cortada"),
        _ => ("Out of action", "Fuera de servicio"),
    }
}

fn fate_label(fate: Fate) -> Pair {
    match fate {
        Fate::Explosion => ("Exploded!", "¡Explotó!"),
        Fate::CookOff => ("Ammunition on fire!", "¡Arde la munición!"),
        Fate::Burn => ("Burning out", "Se quema"),
        Fate::KnockedOut => ("Crew knocked out", "Sin tripulación"),
    }
}
