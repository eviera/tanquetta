//! El comandante del tanque del jugador: canta los tanques enemigos que ve, una vez cada uno, y contesta cuando se lo llama.
//!
//! Ve igual que las tripulaciones enemigas (`ai::watch`) y con las mismas reglas: una loma, una casa o una chumbera le tapan la vista,
//! de noche ve menos y lo que tiene atrás le cuesta más. No sabe nada que no haya visto. La distancia la calcula a ojo, con un error
//! que crece con ella; en el Abrams se la da el láser.
//!
//! También avisa lo que se rompe en el propio tanque, y cuándo vuelve a andar.
//!
//! Si hay varios, primero va el más peligroso: el que les apunta o les tiró, después el que los puede perforar, y recién ahí el más cercano.

mod speech;
#[cfg(test)]
mod tests;
mod voice;

use std::{cmp::Ordering, collections::VecDeque, path::PathBuf};

use armor::Face;
use avian3d::prelude::*;
use bevy::{platform::collections::HashMap, prelude::*};
use common::prefs;
use map::{Crew, Model, Skill};

use crate::{
    ai::{Lines, eyes, landmarks, watch},
    controls::{AskCommander, Player},
    damage::{Damage, Dying, faults::FaultNews},
    mission::Mission,
    sky::Daylight,
    vehicle::{
        Tank, Turret,
        spec::{Reticle, TankSpec},
    },
    weapons::{Armament, Dice, Fired, Impact, muzzles},
};
use speech::{Call, Distance, Tongue, Voice};

/// Cuándo habla.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Talk {
    /// Canta lo que ve, y contesta.
    #[default]
    Always,
    /// Solo contesta.
    Asked,
    Never,
}

impl Talk {
    pub const ALL: [Self; 3] = [Self::Always, Self::Asked, Self::Never];

    fn code(self) -> &'static str {
        match self {
            Self::Always => "siempre",
            Self::Asked => "si-lo-llaman",
            Self::Never => "nunca",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|talk| talk.code() == code)
    }
}

/// Dónde se recuerda. Las capturas no lo leen ni lo guardan.
#[derive(Resource)]
struct Saved(Option<PathBuf>);

/// Lo que ve bien: el del jugador es tan bueno como una tripulación veterana. ESTIMADO.
fn crew() -> &'static Crew {
    Skill::Veteran.crew().expect("la veterana pelea")
}

/// Segundos que espera antes de cantar, por si aparecen más juntos, y al empezar la partida.
const GATHER: f32 = 0.5;
const SETTLE: f32 = 2.0;
/// Segundos entre un grito y el siguiente.
const PAUSE: f32 = 0.7;
/// Segundos sin ver a uno para dejar de darlo por visto.
const LOST: f32 = 0.5;
/// Segundos que cuenta como el que les tiró.
const GRUDGE: f32 = 12.0;
/// Segundos entre dos avisos de que les tiran, y los que vale uno.
const ALARM_WAIT: f32 = 20.0;
const ALARM_LASTS: f32 = 1.5;
/// Segundos que sigue señalando para donde cantó, para el que se ponga los binoculares.
const POINTING: f32 = 12.0;
/// Metros a los que un tiro ajeno cuenta como que les tiran.
const CLOSE_CALL: f32 = 25.0;
/// Uno está apuntando si su cañón pasa a menos de esto, en radianes.
const AIMED: f32 = 0.05;
/// Los que están juntos se cantan juntos: diferencia de dirección, en radianes, y de distancia, en proporción.
const TOGETHER: f32 = 0.35;
const SPREAD: f32 = 1.35;
/// Segundos que una avería sigue siendo noticia.
const NEWS: f32 = 5.0;
/// Gritos con los que contesta, como mucho.
const ANSWERS: usize = 3;

/// Lo que sabe de un enemigo.
#[derive(Default, Debug)]
struct Sighting {
    /// Sospecha, de 0 a 1.
    awareness: f32,
    known: bool,
    /// Segundos desde que no lo ve.
    unseen: f32,
    /// Dónde lo vio por última vez.
    place: Vec3,
    called: bool,
    /// Cuánto le erra a su distancia, de −1 a 1.
    slip: f32,
    /// Cuánto se nota todavía su último tiro.
    flash: f32,
    /// Segundos que le quedan como el que les tiró.
    grudge: f32,
}

impl Sighting {
    fn visible(&self) -> bool {
        self.known && self.unseen < LOST
    }
}

#[derive(Resource)]
pub struct Commander {
    /// El tanque de esta partida: cuando cambia, empieza de nuevo.
    tank: Option<Entity>,
    voice: Option<(Tongue, Voice)>,
    sightings: HashMap<Entity, Sighting>,
    /// Segundos hasta la próxima mirada, y si mira todo alrededor porque lo llamaron.
    glance: f32,
    sweep: Option<Sweep>,
    /// Segundos que faltan para poder gritar.
    busy: f32,
    /// Segundos que lleva juntando a los que recién aparecen.
    gathering: f32,
    /// De dónde les tiraron sin que viera a nadie, y hace cuánto. Y los segundos hasta poder avisarlo otra vez.
    alarm: Option<(Vec3, f32)>,
    alarm_wait: f32,
    /// Averías que falta avisar, y hace cuánto fueron. Y si ya sabe que se incendian.
    faults: VecDeque<(Call, f32)>,
    burning: bool,
    /// Lo que falta contestar.
    answers: VecDeque<Vec<Entity>>,
    /// Lo último que cantó, y hace cuánto.
    pointed: Option<(Toward, f32)>,
    dice: Dice,
}

/// Hacia dónde señala.
#[derive(Clone, Copy, Debug)]
enum Toward {
    Tank(Entity),
    Way(Vec3),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sweep {
    Asked,
    Done,
}

impl Commander {
    fn new(seed: u64) -> Self {
        Self {
            tank: None,
            voice: None,
            sightings: HashMap::default(),
            glance: 0.0,
            sweep: None,
            busy: SETTLE,
            gathering: 0.0,
            alarm: None,
            alarm_wait: 0.0,
            faults: VecDeque::new(),
            burning: false,
            answers: VecDeque::new(),
            pointed: None,
            dice: Dice(seed),
        }
    }

    pub fn voice(&self) -> Option<Voice> {
        self.voice.map(|(_, voice)| voice)
    }

    /// El lugar de lo último que cantó, si fue recién. Vale una vez: después se mira para donde se quiera. Es donde lo vio, no donde esté.
    pub fn pointing(&mut self, eye: Vec3) -> Option<Vec3> {
        match self.pointed.take()?.0 {
            Toward::Tank(tank) => self.sightings.get(&tank).map(|sighting| sighting.place + Vec3::Y * 1.3),
            Toward::Way(way) => Some(eye + way.normalize_or_zero() * 1000.0),
        }
    }

    /// Partida nueva: olvida todo y se sortea quién habla.
    fn enlist(&mut self, tank: Entity, model: Model) {
        let mut dice = Dice(self.dice.0);
        let tongue = Tongue::of(model);
        let voice = tongue.voices()[(dice.roll() >= 0.5) as usize];
        *self = Self { tank: Some(tank), voice: Some((tongue, voice)), dice, ..Self::new(0) };
    }
}

/// Gritó algo.
#[derive(Message, Clone, Debug)]
pub struct Said {
    voice: Voice,
    tongue: Tongue,
    /// Sin nada, no pudo contestar.
    call: Option<Call>,
    /// Lo que gritó, en su idioma, y los pedazos de la grabación.
    words: String,
    takes: Vec<(f32, f32)>,
    /// Segundos que tarda en decirlo.
    lasts: f32,
}

pub struct CommanderPlugin {
    pub remember: bool,
    pub subtitles: bool,
}

impl Plugin for CommanderPlugin {
    fn build(&self, app: &mut App) {
        let file = self.remember.then(|| prefs::file("comandante.txt")).flatten();
        let talk = prefs::read(file.as_deref()).and_then(|code| Talk::from_code(&code)).unwrap_or_default();
        app.insert_resource(talk)
            .insert_resource(Saved(file))
            .add_plugins((LookoutPlugin, voice::VoicePlugin { subtitles: self.subtitles }))
            .add_systems(PostUpdate, save.run_if(resource_changed::<Talk>.and_then(not(resource_added::<Talk>))));
    }
}

fn save(talk: Res<Talk>, file: Res<Saved>) {
    if let Err(error) = prefs::write(file.0.as_deref(), talk.code()) {
        warn!("{error}");
    }
}

/// Lo que ve y lo que decide gritar, sin sonido ni letras.
struct LookoutPlugin;

impl Plugin for LookoutPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Talk>()
            .insert_resource(Commander::new(0x1943))
            .add_message::<Said>()
            .add_message::<AskCommander>()
            .add_message::<FaultNews>()
            .add_systems(Startup, |dice: Option<Res<Dice>>, mut commander: ResMut<Commander>| {
                if let Some(dice) = dice {
                    commander.dice = Dice(dice.0 ^ 0xC0A1);
                }
            })
            .add_systems(FixedUpdate, look)
            .add_systems(Update, (inspect, decide).chain().after(crate::world::Restarting));
    }
}

type Own<'a> = (Entity, &'a Tank, &'a Turret, &'a Position, &'a Rotation, Option<&'a Damage>);
type Foe<'a> = (Entity, &'a Tank, &'a Turret, &'a Position, &'a Rotation, &'a LinearVelocity, Option<&'a Armament>);
/// Los enemigos que todavía pelean: ni carcasas ni los que ya están fuera de combate.
type Alive = (With<Damage>, Without<Player>, Without<Dying>);

fn pose(position: &Position, rotation: &Rotation) -> Transform {
    Transform::from_translation(position.0).with_rotation(rotation.0)
}

/// Si puede ver y hablar.
fn is_well(damage: Option<&Damage>) -> bool {
    damage.is_none_or(|damage| damage.condition.crewman_well(&damage.armor, "comandante"))
}

fn has_laser(spec: &TankSpec) -> bool {
    spec.turret.sight.as_ref().is_some_and(|sight| sight.reticle == Reticle::Laser)
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn look(
    time: Res<Time>,
    daylight: Option<Res<Daylight>>,
    lines: Lines,
    mut fired: MessageReader<Fired>,
    mut impacts: MessageReader<Impact>,
    player: Query<Own, (With<Player>, Without<Dying>)>,
    foes: Query<Foe, Alive>,
    mut commander: ResMut<Commander>,
) {
    let commander = &mut *commander;
    let Ok((own, Tank(spec), turret, position, rotation, damage)) = player.single() else {
        fired.clear();
        impacts.clear();
        return;
    };
    if commander.tank != Some(own) {
        commander.enlist(own, spec.model);
    }
    let dt = time.delta_secs();
    let place = pose(position, rotation);
    let eye = eyes(spec, place);

    for shot in fired.read().filter(|shot| shot.shooter != own) {
        if let Some(sighting) = commander.sightings.get_mut(&shot.shooter) {
            sighting.flash = sighting.flash.max(0.8 * (shot.caliber / 0.02).sqrt());
        }
    }
    commander.alarm = commander.alarm.map(|(way, age)| (way, age + dt)).filter(|&(_, age)| age < ALARM_LASTS);
    commander.alarm_wait -= dt;
    for impact in impacts.read().filter(|impact| impact.shooter != own) {
        if impact.target != Some(own) && impact.point.distance(position.0) > CLOSE_CALL {
            continue;
        }
        let sighting = commander.sightings.entry(impact.shooter).or_default();
        sighting.grudge = GRUDGE;
        if !sighting.known && commander.alarm_wait <= 0.0 {
            // Sabe para qué lado, porque vio venir el tiro, y se pone a buscar ahí.
            commander.alarm = Some((-impact.velocity, 0.0));
            sighting.awareness = sighting.awareness.max(0.4);
        }
    }

    commander.glance -= dt;
    let sweep = commander.sweep == Some(Sweep::Asked);
    if (commander.glance > 0.0 && !sweep) || !is_well(damage) {
        return;
    }
    let elapsed = watch::GLANCE;
    commander.glance = elapsed;
    let light = if has_laser(spec) { 1.0 } else { daylight.map_or(1.0, |daylight| watch::light(&daylight)) };
    let ahead = place.rotation * Quat::from_rotation_y(turret.yaw) * Vec3::NEG_Z;
    commander.sightings.retain(|&tank, _| foes.contains(tank));
    for (tank, Tank(target), _, at, facing, velocity, _) in &foes {
        let sighting = commander.sightings.entry(tank).or_default();
        sighting.flash = (sighting.flash - elapsed / watch::AFTERGLOW).max(0.0);
        sighting.grudge = (sighting.grudge - elapsed).max(0.0);
        sighting.unseen += elapsed;
        let mut reach = watch::reach(crew(), target.model, velocity.0.length(), sighting.flash, light);
        if sighting.known {
            reach *= 1.5;
        }
        let way = at.0 - eye;
        let distance = way.length();
        let foe = pose(at, facing);
        let points = landmarks(target).map(|point| foe.transform_point(point));
        let seen = if distance > reach { 0 } else { points.iter().filter(|&&point| lines.sees(eye, point, [own, tank])).count() };
        if seen == 0 {
            if !sighting.known {
                sighting.awareness = (sighting.awareness - elapsed / 10.0).max(0.0);
            }
            continue;
        }
        if !sighting.known {
            let attention = watch::attention(crew(), ahead.angle_between(way));
            let share = seen as f32 / points.len() as f32;
            sighting.awareness += elapsed * watch::suspicion(crew(), distance, reach, share, attention);
            // Si lo llamaron, mira bien para todos lados.
            if sighting.awareness < 1.0 && !sweep {
                continue;
            }
            sighting.known = true;
            sighting.slip = commander.dice.range(-1.0, 1.0);
        }
        (sighting.unseen, sighting.place) = (0.0, at.0);
    }
    if sweep {
        commander.sweep = Some(Sweep::Done);
    }
}

/// Un enemigo a la vista, con lo que importa para elegir a cuál cantar.
#[derive(Clone, Copy, Debug)]
struct Mark {
    tank: Entity,
    model: Model,
    /// Hacia él, desde los ojos del comandante.
    way: Vec3,
    aims: bool,
    pierces: bool,
}

impl Mark {
    /// Primero, el más peligroso.
    fn rank(&self, other: &Self) -> Ordering {
        let key = |mark: &Self| (mark.aims, mark.pierces);
        key(other).cmp(&key(self)).then(self.way.length().total_cmp(&other.way.length()))
    }

    fn beside(&self, other: &Self) -> bool {
        let (near, far) = (self.way.length().min(other.way.length()), self.way.length().max(other.way.length()));
        self.way.xz().angle_to(other.way.xz()).abs() < TOGETHER && far < near * SPREAD
    }
}

/// El primero y los que están al lado de él. Los saca de la lista.
fn take_group(marks: &mut Vec<Mark>) -> Vec<Mark> {
    let Some(&lead) = marks.first() else { return Vec::new() };
    marks.extract_if(.., |mark| lead.beside(mark)).collect()
}

/// Hora del reloj hacia la que queda algo, con las 12 adelante del casco.
fn hour(hull: Quat, way: Vec3) -> u32 {
    let ahead = (hull * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y);
    // Con +Z hacia el sur, este ángulo crece en el sentido de las agujas.
    let twelfths = (ahead.angle_to(way.xz()) / std::f32::consts::TAU * 12.0).round() as i32;
    match twelfths.rem_euclid(12) {
        0 => 12,
        hour => hour as u32,
    }
}

/// Si alguna de sus municiones pasa la chapa más fina del lado que se le da.
fn can_pierce(armament: &Armament, damage: &Damage, hull: Quat, way: Vec3) -> bool {
    let side = (hull * Vec3::NEG_Z).angle_between(way).to_degrees();
    let face = match side {
        ..45.0 => Face::Front,
        ..135.0 => Face::Side,
        _ => Face::Rear,
    };
    let gun = &armament.cannon;
    let rounds = (0..gun.weapon.rounds.len()).filter(|&round| armament.remaining(round) > 0);
    rounds.map(|round| gun.capacity(round, way.length() as f64)).fold(0.0, f64::max) > damage.armor.thinnest(face)
}

/// Un grito sobre un grupo: la dirección y la distancia son las del primero.
fn call(group: &[Mark], sightings: &HashMap<Entity, Sighting>, own: &TankSpec, hull: Quat) -> Option<Call> {
    let lead = group.first()?;
    let distance = lead.way.length();
    let slip = if has_laser(own) { 0.0 } else { sightings.get(&lead.tank).map_or(0.0, |sighting| sighting.slip) };
    // A ojo: de cerca casi no le erra, a 1.000 m, hasta un 11 %. ESTIMADO.
    let guess = distance * (1.0 + slip * (0.03 + 0.08 * (distance / 1000.0).min(1.5)));
    Some(Call::Tanks {
        model: Some(lead.model).filter(|model| group.iter().all(|mark| mark.model == *model)),
        count: group.len(),
        hour: hour(hull, lead.way),
        distance: Distance::tell(own.model, guess),
    })
}

/// Se entera de lo que se rompe y de lo que se arregla en su tanque.
fn inspect(
    time: Res<Time>,
    mut news: MessageReader<FaultNews>,
    player: Query<&Damage, (With<Player>, Without<Dying>)>,
    mut commander: ResMut<Commander>,
) {
    let commander = &mut *commander;
    for (_, age) in &mut commander.faults {
        *age += time.delta_secs();
    }
    commander.faults.retain(|&(_, age)| age < NEWS);
    for news in news.read().filter(|news| commander.tank == Some(news.tank)) {
        let call = if news.fixed { Call::Fixed } else { Call::Lost(news.fault) };
        // Dos arreglos seguidos se festejan una vez.
        if !commander.faults.iter().any(|&(waiting, _)| waiting == call) {
            commander.faults.push_back((call, 0.0));
        }
    }
    let burning = player.single().is_ok_and(|damage| damage.condition.on_fire());
    if burning && !commander.burning {
        commander.faults.push_front((Call::Burning, 0.0));
    }
    commander.burning = burning;
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn decide(
    time: Res<Time>,
    talk: Res<Talk>,
    mission: Option<Res<Mission>>,
    player: Query<Own, (With<Player>, Without<Dying>)>,
    foes: Query<Foe, Alive>,
    mut asked: MessageReader<AskCommander>,
    mut commander: ResMut<Commander>,
    mut said: MessageWriter<Said>,
) {
    let commander = &mut *commander;
    let asked = asked.read().count() > 0;
    let over = mission.is_some_and(|mission| mission.over());
    let ready = player.single().ok().filter(|_| *talk != Talk::Never && !over);
    let (Some((own, Tank(spec), turret, position, rotation, damage)), Some((tongue, voice))) = (ready, commander.voice) else {
        commander.answers.clear();
        commander.sweep = None;
        return;
    };
    if commander.tank != Some(own) {
        return;
    }
    commander.busy -= time.delta_secs();
    commander.pointed =
        commander.pointed.map(|(toward, age)| (toward, age + time.delta_secs())).filter(|&(_, age)| age < POINTING);
    if !is_well(damage) {
        commander.answers.clear();
        if asked && commander.busy <= 0.0 {
            commander.busy = 2.0;
            said.write(Said { voice, tongue, call: None, words: "…".into(), takes: Vec::new(), lasts: 1.0 });
        }
        return;
    }
    // Llamarlo de nuevo mientras contesta no lo hace empezar otra vez.
    let answering = !commander.answers.is_empty() || commander.sweep.is_some();
    if asked && !answering {
        commander.sweep = Some(Sweep::Asked);
    }

    let hull = rotation.0;
    let eye = eyes(spec, pose(position, rotation));
    let mark = |tank: Entity| {
        let sighting = commander.sightings.get(&tank).filter(|sighting| sighting.visible())?;
        let (_, Tank(target), aim, at, facing, _, armament) = foes.get(tank).ok()?;
        let way = at.0 - eye;
        let [(_, axis), _] = muzzles(target, aim, pose(at, facing));
        let aims = sighting.grudge > 0.0 || axis.xz().angle_to(-way.xz()).abs() < AIMED;
        let pierces = armament.zip(damage).is_some_and(|(armament, damage)| can_pierce(armament, damage, hull, way));
        Some(Mark { tank, model: target.model, way, aims, pierces })
    };
    let mut say = |call: Call, dice: &mut Dice| {
        let words = voice::utter(voice, tongue, call, dice);
        debug!("comandante: {} ({:?})", words.words, call);
        let lasts = words.lasts;
        said.write(words);
        lasts + PAUSE
    };

    if commander.sweep == Some(Sweep::Done) {
        let mut marks: Vec<Mark> = commander.sightings.keys().filter_map(|&tank| mark(tank)).collect();
        marks.sort_by(Mark::rank);
        // Si el jugador le está apuntando a uno, la pregunta es por ese.
        let aim = turret.target.map(|target| target - eye);
        let off = |mark: &Mark| aim.map_or(f32::INFINITY, |aim| aim.angle_between(mark.way));
        let picked = marks.iter().copied().filter(|mark| off(mark) < AIMED).min_by(|a, b| off(a).total_cmp(&off(b)));
        let groups: Vec<Vec<Mark>> = match picked {
            Some(mark) => vec![vec![mark]],
            None => std::iter::from_fn(|| Some(take_group(&mut marks)).filter(|group| !group.is_empty())).take(ANSWERS).collect(),
        };
        commander.sweep = None;
        commander.alarm = None;
        if groups.is_empty() {
            commander.busy = say(Call::Nothing, &mut commander.dice);
            return;
        }
        // Contesta enseguida, aunque estuviera diciendo otra cosa.
        commander.busy = 0.0;
        commander.answers = groups.iter().map(|group| group.iter().map(|mark| mark.tank).collect()).collect();
    }
    if commander.busy > 0.0 || commander.sweep.is_some() {
        return;
    }

    let group: Vec<Mark> = if let Some(tanks) = commander.answers.pop_front() {
        // La hora y la distancia son las de ahora, no las de cuando lo llamaron.
        tanks.into_iter().filter_map(mark).collect()
    } else if *talk != Talk::Always {
        return;
    } else if let Some((call, _)) = commander.faults.pop_front() {
        commander.busy = say(call, &mut commander.dice);
        return;
    } else if let Some((way, _)) = commander.alarm.take() {
        commander.alarm_wait = ALARM_WAIT;
        commander.pointed = Some((Toward::Way(way), 0.0));
        commander.busy = say(Call::UnderFire { hour: hour(hull, way) }, &mut commander.dice);
        return;
    } else {
        let fresh = commander.sightings.iter().filter(|(_, sighting)| !sighting.called).filter_map(|(&tank, _)| mark(tank));
        let mut fresh: Vec<Mark> = fresh.collect();
        commander.gathering = if fresh.is_empty() { 0.0 } else { commander.gathering + time.delta_secs() };
        if commander.gathering < GATHER {
            return;
        }
        fresh.sort_by(Mark::rank);
        take_group(&mut fresh)
    };
    if let Some(call) = call(&group, &commander.sightings, spec, hull) {
        commander.busy = say(call, &mut commander.dice);
        commander.pointed = group.first().map(|lead| (Toward::Tank(lead.tank), 0.0));
        for mark in &group {
            if let Some(sighting) = commander.sightings.get_mut(&mark.tank) {
                sighting.called = true;
            }
        }
    }
}
