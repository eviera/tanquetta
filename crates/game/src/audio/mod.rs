//! Sonido: disparos, impactos, explosiones, y el motor y las orugas de cada tanque.
//!
//! Lo que suena lejos se oye **tarde**: cada sonido espera lo que tarda en llegar a 340 m/s hasta la cámara. La intensidad
//! baja con la distancia y los estallidos lejanos usan una grabación apagada, porque el aire se lleva primero los agudos.
//!
//! Los archivos salen de `tools/audio/build_audio.py`. Los niveles son `ESTIMADOS`: buscan que se entienda qué pasa, no
//! reproducir decibeles.

mod mixer;

use std::{collections::HashMap, sync::Arc};

use armor::Verdict;
use bevy::{
    audio::{AddAudioSource, Source},
    prelude::*,
};
use cpal::traits::{DeviceTrait, HostTrait};

use map::Model;

use crate::{
    camera::{self, Orbit},
    controls::Player,
    damage::{Damage, Dying, TankHit, crash::Crash},
    menu::{Blip, Menu},
    tank::TankModel,
    vehicle::{Driver, Tank, VehicleState},
    weapons::{Armament, Dice, Fired, Impact, Surface, gun::Gun},
    world::{Restart, Restarting},
};
pub use mixer::Recorder;
pub use mixer::{Desk, Knobs, Tape};
use mixer::{Hearing, Output};

/// Velocidad del sonido en el aire, en m/s.
const SPEED_OF_SOUND: f32 = 340.0;
/// Desde qué distancia se usa la grabación apagada, en metros.
const FAR: f32 = 130.0;
/// Sonidos sueltos a la vez, como mucho.
const VOICES: usize = 48;
/// Por debajo de este volumen no se oye.
const SILENCE: f32 = 0.004;
/// Cuánto se inclina hacia un parlante lo que viene justo de ese lado, de 0 a 1.
const PAN: f32 = 0.8;
/// Lo que tarda el sonido en dar la vuelta a la cabeza, en segundos.
const HEAD: f32 = 0.00065;
/// Calibre desde el que un tiro es de cañón, en metros.
const CANNON: f32 = 0.015;
/// Y desde el que se carga de a un tiro.
const BIG: f32 = 0.037;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clip {
    Pzgr39,
    Pzgr40,
    Sprgr39,
    Mg34,
    /// Cañón de 88 mm del Tiger, con perforante y con explosiva.
    Gun88,
    Gun88He,
    /// Cañón de 75 mm del Sherman, con perforante y con explosiva.
    Gun75,
    Gun75He,
    M1919,
    /// Cañón de 120 mm del Abrams, con flecha y con carga hueca.
    Gun120,
    Gun120Heat,
    M240,
    /// Vaina que cae adentro de la torreta.
    Case,
    MagazineOut,
    MagazineIn,
    /// Cañón que se carga de a un tiro: se abre el cierre y cae la vaina; entra el proyectil y se cierra.
    BreechOpen,
    BreechClose,
    /// Pegó en acero y no pasó.
    Clang,
    Ricochet,
    Pierce,
    /// Bala de fusil contra acero.
    Tick,
    Sand,
    Rock,
    /// Estallido de un proyectil explosivo de 2 cm.
    Burst,
    TrackBreak,
    Explosion,
    /// Vaina que revienta en un incendio.
    Pop,
    PanzerIdle,
    PanzerRun,
    PanzerTracks,
    TigerIdle,
    TigerRun,
    TigerTracks,
    ShermanIdle,
    ShermanRun,
    ShermanTracks,
    AbramsIdle,
    AbramsRun,
    AbramsTracks,
    Fire,
    /// Pólvora que arde a chorro.
    Jet,
    /// Viento del desierto, en la presentación.
    Wind,
}

struct Recording {
    clip: Clip,
    file: &'static str,
    variants: usize,
    volume: f32,
    /// Metros a los que el volumen cae a la mitad.
    reach: f32,
    /// Si tiene una versión para cuando está lejos.
    far: bool,
}

const fn recording(clip: Clip, file: &'static str, variants: usize, volume: f32, reach: f32, far: bool) -> Recording {
    Recording { clip, file, variants, volume, reach, far }
}

const RECORDINGS: [Recording; 42] = [
    recording(Clip::Pzgr39, "pzgr39", 3, 0.80, 60.0, false),
    recording(Clip::Pzgr40, "pzgr40", 3, 0.85, 60.0, false),
    recording(Clip::Sprgr39, "sprgr39", 3, 0.80, 60.0, false),
    recording(Clip::Mg34, "mg34", 4, 0.42, 60.0, false),
    recording(Clip::Gun88, "gun88", 3, 1.00, 130.0, false),
    recording(Clip::Gun88He, "gun88he", 3, 1.00, 130.0, false),
    recording(Clip::Gun75, "gun75", 3, 1.00, 110.0, false),
    recording(Clip::Gun75He, "gun75he", 3, 1.00, 110.0, false),
    recording(Clip::M1919, "m1919", 4, 0.42, 60.0, false),
    recording(Clip::Gun120, "gun120", 3, 1.00, 160.0, false),
    recording(Clip::Gun120Heat, "gun120heat", 3, 1.00, 160.0, false),
    recording(Clip::M240, "m240", 4, 0.42, 60.0, false),
    recording(Clip::Case, "case", 4, 0.12, 6.0, false),
    recording(Clip::MagazineOut, "magazine_out", 1, 0.32, 10.0, false),
    recording(Clip::MagazineIn, "magazine_in", 1, 0.38, 10.0, false),
    recording(Clip::BreechOpen, "breech_open", 1, 0.40, 10.0, false),
    recording(Clip::BreechClose, "breech_close", 1, 0.45, 10.0, false),
    recording(Clip::Clang, "clang", 4, 0.85, 32.0, false),
    recording(Clip::Ricochet, "ricochet", 4, 0.45, 30.0, false),
    recording(Clip::Pierce, "pierce", 3, 1.00, 42.0, false),
    recording(Clip::Tick, "tick", 4, 0.40, 18.0, false),
    recording(Clip::Sand, "sand", 4, 0.45, 20.0, false),
    recording(Clip::Rock, "rock", 4, 0.50, 24.0, false),
    recording(Clip::Burst, "burst", 3, 0.85, 45.0, true),
    recording(Clip::TrackBreak, "track_break", 2, 0.85, 36.0, false),
    recording(Clip::Explosion, "explosion", 2, 1.00, 170.0, true),
    recording(Clip::Pop, "pop", 3, 0.45, 38.0, false),
    recording(Clip::PanzerIdle, "panzer_idle", 1, 0.60, 16.0, false),
    recording(Clip::PanzerRun, "panzer_run", 1, 0.85, 18.0, false),
    recording(Clip::PanzerTracks, "panzer_tracks", 1, 0.60, 14.0, false),
    recording(Clip::TigerIdle, "tiger_idle", 1, 0.85, 22.0, false),
    recording(Clip::TigerRun, "tiger_run", 1, 1.20, 28.0, false),
    recording(Clip::TigerTracks, "tiger_tracks", 1, 0.95, 24.0, false),
    recording(Clip::ShermanIdle, "sherman_idle", 1, 0.80, 20.0, false),
    recording(Clip::ShermanRun, "sherman_run", 1, 1.20, 26.0, false),
    recording(Clip::ShermanTracks, "sherman_tracks", 1, 0.90, 22.0, false),
    recording(Clip::AbramsIdle, "abrams_idle", 1, 0.75, 20.0, false),
    recording(Clip::AbramsRun, "abrams_run", 1, 1.05, 24.0, false),
    recording(Clip::AbramsTracks, "abrams_tracks", 1, 0.90, 24.0, false),
    recording(Clip::Fire, "fire", 1, 1.00, 26.0, false),
    recording(Clip::Jet, "jet", 1, 1.40, 60.0, false),
    recording(Clip::Wind, "wind", 1, 1.00, 60.0, false),
];

impl Clip {
    fn recording(self) -> &'static Recording {
        RECORDINGS.iter().find(|recording| recording.clip == self).expect("cada sonido tiene su grabación")
    }

    /// Volumen a cierta distancia.
    fn heard(self, distance: f32) -> f32 {
        let Recording { volume, reach, .. } = self.recording();
        volume * reach / (reach + distance)
    }
}

/// Pide un sonido en un lugar del mapa.
#[derive(Message, Clone, Copy)]
pub struct Sound {
    pub clip: Clip,
    pub at: Vec3,
    pub gain: f32,
    /// Segundos hasta que se produce.
    pub after: f32,
}

impl Sound {
    pub fn new(clip: Clip, at: Vec3) -> Self {
        Self { clip, at, gain: 1.0, after: 0.0 }
    }

    fn gain(self, gain: f32) -> Self {
        Self { gain, ..self }
    }

    fn after(self, after: f32) -> Self {
        Self { after, ..self }
    }
}

/// Volumen general, y dónde se guarda lo que sale. Las capturas son mudas, para no hacer ruido.
#[derive(Resource, Clone)]
pub struct Speakers {
    pub volume: f32,
    pub recorder: Option<Recorder>,
}

impl Default for Speakers {
    fn default() -> Self {
        Self { volume: 1.0, recorder: None }
    }
}

pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<Output>()
            .init_resource::<Speakers>()
            .init_resource::<Echoes>()
            .add_message::<Sound>()
            .add_systems(Startup, (load, switch_on))
            .add_systems(Update, decode)
            .add_systems(
                Update,
                (
                    hush.after(Restarting).run_if(on_message::<Restart>),
                    (hear_shots, hear_impacts, hear_crashes, hear_reloads),
                    arrive,
                    (start_hums, run_hums),
                    steer_voices,
                    play_menu.run_if(resource_exists::<Menu>),
                )
                    .chain()
                    .after(camera::CameraSet),
            );
    }
}

/// Una grabación: el archivo y, cuando ya se cargó, sus muestras.
type Slot = (Handle<AudioSource>, Option<Tape>);

#[derive(Resource)]
struct Library(HashMap<&'static str, Vec<Slot>>);

impl Library {
    fn tape(&self, clip: Clip, variant: usize) -> Option<Tape> {
        self.0[clip.recording().file][variant].1.clone()
    }
}

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    let library = RECORDINGS.iter().map(|recording| {
        let near = (1..=recording.variants).map(|i| format!("audio/{}_{i}.ogg", recording.file));
        let far = recording.far.then(|| format!("audio/{}_far.ogg", recording.file));
        (recording.file, near.chain(far).map(|path| (assets.load(path), None)).collect())
    });
    commands.insert_resource(Library(library.collect()));
}

/// Frecuencia de la salida de audio del sistema.
fn output_rate() -> u32 {
    let device = cpal::default_host().default_output_device();
    device.and_then(|device| device.default_output_config().ok()).map_or(48_000, |config| config.sample_rate())
}

fn switch_on(mut commands: Commands, speakers: Res<Speakers>, mut outputs: ResMut<Assets<Output>>) {
    let (desk, mixer) = mixer::new(output_rate(), speakers.volume, speakers.recorder.clone());
    commands.insert_resource(desk);
    commands.spawn(AudioPlayer(outputs.add(Output::new(mixer))));
}

/// Descomprime una grabación por cuadro, para que el arranque no se trabe.
fn decode(mut library: ResMut<Library>, sources: Res<Assets<AudioSource>>, mut done: Local<bool>) {
    if *done {
        return;
    }
    let mut waiting = library.0.values_mut().flatten().filter(|(_, tape)| tape.is_none()).peekable();
    *done = waiting.peek().is_none();
    let ready = waiting.find_map(|(handle, tape)| sources.get(&*handle).map(|source| (source, tape)));
    if let Some((source, tape)) = ready {
        let decoder = source.decoder();
        let rate = decoder.sample_rate().get() as f32;
        *tape = Some(Tape { samples: decoder.collect(), rate });
    }
}

/// Cómo llega algo que está en esa dirección y a esa distancia, en los ejes del oyente: +X derecha, +Z atrás.
///
/// Son las pistas con las que el oído ubica un sonido. De costado llega antes y más nítido a un oído, porque la cabeza tapa al
/// otro. De atrás llega algo más apagado. De lejos el aire se lleva los agudos y el eco del terreno pesa más.
fn hear(away: Vec3, gain: f32, pitch: f32) -> Hearing {
    let distance = away.length();
    let toward = away.normalize_or(Vec3::NEG_Z);
    let side = toward.x * PAN;
    let air = 18_000.0 / (1.0 + distance / 60.0) * (1.0 - 0.35 * toward.z.max(0.0));
    let shadow = |hidden: f32| air * (1.0 - 0.65 * hidden.max(0.0));
    Hearing {
        volume: [(1.0 - side).sqrt() * 0.5 * gain, (1.0 + side).sqrt() * 0.5 * gain],
        cutoff: [shadow(toward.x), shadow(-toward.x)],
        lag: toward.x * HEAD,
        echo: 0.45 * gain * distance / (distance + 150.0),
        pitch,
    }
}

/// Lo que llega por los auriculares: igual en los dos oídos, sin espacio alrededor.
pub fn by_radio(volume: f32) -> Hearing {
    Hearing { volume: [volume * 0.5; 2], cutoff: [9_000.0; 2], lag: 0.0, echo: 0.0, pitch: 1.0 }
}

/// Un punto del mapa visto desde la cámara.
fn from_camera(camera: &Transform, at: Vec3) -> Vec3 {
    camera.rotation.inverse() * (at - camera.translation)
}

/// Sonidos que ya se produjeron y todavía no llegaron, con el momento en que salieron.
#[derive(Resource, Default)]
struct Echoes(Vec<(f32, Sound)>);

/// Un sonido suelto que se está oyendo.
#[derive(Component)]
struct Voice {
    at: Vec3,
    gain: f32,
    pitch: f32,
    knobs: Arc<Knobs>,
}

/// Si lo que salió en `left` ya llegó hasta `distance`.
fn has_arrived(now: f32, left: f32, distance: f32) -> bool {
    now - left >= distance / SPEED_OF_SOUND
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn arrive(
    mut commands: Commands,
    time: Res<Time>,
    desk: Res<Desk>,
    library: Res<Library>,
    mut dice: Local<Dice>,
    mut sounds: MessageReader<Sound>,
    mut echoes: ResMut<Echoes>,
    camera: Single<&Transform, With<Orbit>>,
    voices: Query<(), With<Voice>>,
) {
    let now = time.elapsed_secs();
    echoes.0.extend(sounds.read().map(|sound| (now + sound.after, *sound)));
    let mut room = VOICES.saturating_sub(voices.iter().len());
    echoes.0.retain(|&(left, sound)| {
        let away = from_camera(&camera, sound.at);
        let distance = away.length();
        if !has_arrived(now, left, distance) {
            return true;
        }
        let gain = sound.clip.heard(distance) * sound.gain;
        if gain < SILENCE || room == 0 {
            return false;
        }
        room -= 1;
        let Recording { file, variants, far, .. } = sound.clip.recording();
        let pick =
            if *far && distance > FAR { *variants } else { (dice.range(0.0, *variants as f32) as usize).min(variants - 1) };
        let Some(tape) = library.tape(sound.clip, pick) else { return false };
        debug!("suena {file} a {distance:.0} m, volumen {gain:.2}, {:.2} s después", now - left);
        // Apenas más grave o más agudo cada vez, para que no suene a repetición.
        let pitch = dice.range(0.95, 1.05);
        let knobs = desk.play(tape, false, 0.0, hear(away, gain, pitch));
        commands.spawn(Voice { at: sound.at, gain, pitch, knobs });
        false
    });
}

/// Mantiene cada sonido en su dirección aunque la cámara gire, y retira los que terminaron.
fn steer_voices(mut commands: Commands, camera: Single<&Transform, With<Orbit>>, voices: Query<(Entity, &Voice)>) {
    for (entity, voice) in &voices {
        if voice.knobs.finished() {
            commands.entity(entity).despawn();
            continue;
        }
        voice.knobs.set(hear(from_camera(&camera, voice.at), voice.gain, voice.pitch));
    }
}

/// Corta todo al empezar de nuevo. Los motores se callan solos cuando desaparece su tanque.
fn hush(mut commands: Commands, mut echoes: ResMut<Echoes>, voices: Query<Entity, With<Voice>>) {
    echoes.0.clear();
    voices.iter().for_each(|voice| commands.entity(voice).despawn());
}

/// Qué suena al disparar cada munición, por su nombre.
const REPORTS: [(&str, Clip); 14] = [
    ("Pzgr. 39", Clip::Pzgr39),
    ("Pzgr. 40", Clip::Pzgr40),
    ("Sprgr. 39", Clip::Sprgr39),
    ("SmK", Clip::Mg34),
    ("88 mm Pzgr. 39", Clip::Gun88),
    ("88 mm Pzgr. 40", Clip::Gun88),
    ("88 mm Sprgr.", Clip::Gun88He),
    ("M61", Clip::Gun75),
    ("M72", Clip::Gun75),
    ("M48", Clip::Gun75He),
    ("M2 AP", Clip::M1919),
    ("M829A1", Clip::Gun120),
    ("M830A1", Clip::Gun120Heat),
    ("M80", Clip::M240),
];

fn hear_shots(mut fired: MessageReader<Fired>, mut sounds: MessageWriter<Sound>) {
    for shot in fired.read() {
        let own = REPORTS.iter().find(|(name, _)| *name == shot.round);
        let Some(&(_, clip)) = own else { continue };
        sounds.write(Sound::new(clip, shot.muzzle));
        // Las vainas de fusil no se oyen, y la del 75 suena con el cierre.
        if !(CANNON..BIG).contains(&shot.caliber) {
            continue;
        }
        sounds.write(Sound::new(Clip::Case, shot.muzzle - shot.direction * 1.5).after(0.32));
    }
}

/// Qué suena cuando un proyectil pega.
fn impact_clips(impact: &Impact) -> Vec<Clip> {
    let shell = impact.caliber > CANNON;
    let mut clips = Vec::new();
    if impact.explosive > 0.0 && impact.ricochet.is_none() {
        clips.push(Clip::Burst);
    }
    match impact.surface {
        Surface::Air => {}
        Surface::Sand => clips.push(Clip::Sand),
        Surface::Rock | Surface::Masonry => clips.push(Clip::Rock),
        Surface::Steel if !shell => clips.push(Clip::Tick),
        Surface::Steel => clips.push(match impact.report.as_ref().map(|report| report.verdict) {
            Some(Verdict::Penetrated) => Clip::Pierce,
            _ => Clip::Clang,
        }),
    }
    // El silbido del que sale despedido, contra acero o roca.
    if shell && impact.ricochet.is_some() && impact.surface != Surface::Sand {
        clips.push(Clip::Ricochet);
    }
    clips
}

fn hear_impacts(
    mut impacts: MessageReader<Impact>,
    mut hits: MessageReader<TankHit>,
    mut sounds: MessageWriter<Sound>,
    places: Query<&Transform>,
) {
    for impact in impacts.read() {
        // De unos 26 kJ, un tiro de 2 cm a media distancia, para abajo.
        let force = (impact.energy / 26_000.0).powf(0.3).clamp(0.3, 1.1);
        for clip in impact_clips(impact) {
            let gain = if clip == Clip::Burst { 1.0 } else { force };
            sounds.write(Sound::new(clip, impact.point).gain(gain));
        }
    }
    for hit in hits.read() {
        if let (Some((_, at)), Ok(place)) = (hit.broken_track, places.get(hit.tank)) {
            sounds.write(Sound::new(Clip::TrackBreak, place.transform_point(at)).after(0.05));
        }
    }
}

/// Chapa contra chapa, contra piedra o contra el suelo.
fn hear_crashes(mut crashes: MessageReader<Crash>, mut sounds: MessageWriter<Sound>) {
    let mut last = None;
    for crash in crashes.read() {
        // Entre dos tanques hay un aviso por cada uno, y es un solo ruido.
        if last.replace(crash.place).is_some_and(|last: Vec3| last.distance(crash.place) < 0.5) {
            continue;
        }
        let force = (crash.energy / 150_000.0).powf(0.3).clamp(0.25, 1.2);
        let clips: &[Clip] = match crash.against {
            Surface::Rock | Surface::Masonry => &[Clip::Clang, Clip::Rock],
            Surface::Sand => &[Clip::Sand],
            _ => &[Clip::Clang],
        };
        sounds.write_batch(clips.iter().map(|&clip| Sound::new(clip, crash.place).gain(force)));
    }
}

/// Segundos antes de terminar la recarga en los que entra el cargador nuevo.
const SEAT: f64 = 0.7;

/// El cargador que sale y el que entra.
fn hear_reloads(
    mut last: Local<[Option<f64>; 2]>,
    player: Query<(&Armament, &Transform), With<Player>>,
    mut sounds: MessageWriter<Sound>,
) {
    let Ok((armament, place)) = player.single() else { return };
    let inside = place.transform_point(Vec3::Y * 1.6);
    for (gun, last) in [&armament.cannon, &armament.coaxial].into_iter().zip(&mut *last) {
        let single = gun.weapon.magazine == 1;
        let (out, seated) = if single { (Clip::BreechOpen, Clip::BreechClose) } else { (Clip::MagazineOut, Clip::MagazineIn) };
        let left = |gun: &Gun| gun.progress().map(|done| (1.0 - done) * gun.weapon.reload);
        let now = left(gun);
        match (*last, now) {
            // Empieza, o empieza otra vez porque se eligió otra munición.
            (None, Some(_)) => _ = sounds.write(Sound::new(out, inside)),
            (Some(before), Some(now)) if now > before => _ = sounds.write(Sound::new(out, inside)),
            (Some(before), Some(now)) if before > SEAT && now <= SEAT => {
                sounds.write(Sound::new(seated, inside));
            }
            _ => {}
        }
        *last = now;
    }
}

/// Un sonido continuo de un tanque.
#[derive(Component)]
struct Hum {
    tank: Entity,
    clip: Clip,
    level: f32,
    pitch: f32,
    /// En qué punto de la grabación arranca, de 0 a 1.
    start: f64,
    /// Falta hasta que la grabación está lista.
    knobs: Option<Arc<Knobs>>,
}

/// Régimen del motor en cada grabación: el que da la misma cantidad de explosiones por segundo.
const PANZER_RPM: (f32, f32) = (600.0, 1560.0);
const TIGER_RPM: (f32, f32) = (700.0, 1700.0);
const SHERMAN_RPM: (f32, f32) = (600.0, 1750.0);
/// En la turbina no hay explosiones que contar: la grabación acelerada es la misma, subida de tono. ESTIMADO.
const ABRAMS_RPM: (f32, f32) = (900.0, 2300.0);
/// Velocidad de las orugas en las grabaciones, en m/s. ESTIMADA.
const TRACKS_SPEED: f32 = 4.5;

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn start_hums(mut commands: Commands, tanks: Query<(Entity, &TankModel), (Added<TankModel>, With<Tank>)>) {
    for (tank, model) in &tanks {
        let own = match model.model {
            Model::PanzerII => [Clip::PanzerIdle, Clip::PanzerRun, Clip::PanzerTracks],
            Model::Tiger => [Clip::TigerIdle, Clip::TigerRun, Clip::TigerTracks],
            Model::Sherman => [Clip::ShermanIdle, Clip::ShermanRun, Clip::ShermanTracks],
            Model::Abrams => [Clip::AbramsIdle, Clip::AbramsRun, Clip::AbramsTracks],
        };
        for (i, clip) in own.into_iter().chain([Clip::Fire, Clip::Jet]).enumerate() {
            // Cada tanque arranca en otro punto de la grabación: si no, dos motores iguales suenan a uno solo con eco.
            let start = (tank.index_u32() as f64 * 0.373 + i as f64 * 0.191).fract();
            commands.spawn(Hum { tank, clip, level: 0.0, pitch: 1.0, start, knobs: None });
        }
    }
}

/// Cuánto suena cada grabación del motor: en ralentí, una; acelerado, la otra.
fn engine_blend(rpm: f32, (idle, run): (f32, f32)) -> (f32, f32) {
    let t = ((rpm - idle * 1.1) / (run * 0.72 - idle * 1.1)).clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (t.cos(), t.sin())
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn run_hums(
    mut commands: Commands,
    time: Res<Time>,
    desk: Res<Desk>,
    library: Res<Library>,
    camera: Single<&Transform, With<Orbit>>,
    tanks: Query<(&Transform, &VehicleState, &Driver, &TankModel, Option<&Damage>, Option<&Dying>), Without<Orbit>>,
    mut hums: Query<(Entity, &mut Hum)>,
) {
    let dt = time.delta_secs();
    for (entity, mut hum) in &mut hums {
        let Ok((place, state, driver, model, damage, dying)) = tanks.get(hum.tank) else {
            commands.entity(entity).despawn();
            continue;
        };
        let running = dying.is_none() && damage.is_none_or(Damage::engine_runs);
        let engine = match model.model {
            Model::PanzerII => PANZER_RPM,
            Model::Tiger => TIGER_RPM,
            Model::Sherman => SHERMAN_RPM,
            Model::Abrams => ABRAMS_RPM,
        };
        let rpm = state.drivetrain.rpm;
        let (idle, run) = engine_blend(rpm, engine);
        // Con carga suena más fuerte que dejándose llevar.
        let load = 0.7 + 0.3 * driver.throttle.abs().max(driver.steer.abs());
        let tracks = state.tracks.iter().map(|track| track.speed.abs()).sum::<f32>() / 2.0;
        let (level, pitch) = match hum.clip {
            // La turbina gira casi siempre igual de rápido: cambia poco de tono.
            Clip::AbramsIdle => (idle * running as u32 as f32, 1.0 + 0.25 * (rpm / engine.0 - 1.0)),
            Clip::AbramsRun => (run * load * running as u32 as f32, 1.0 + 0.35 * (rpm / engine.1 - 1.0)),
            Clip::PanzerIdle | Clip::TigerIdle | Clip::ShermanIdle => (idle * running as u32 as f32, rpm / engine.0),
            Clip::PanzerRun | Clip::TigerRun | Clip::ShermanRun => (run * load * running as u32 as f32, rpm / engine.1),
            Clip::PanzerTracks | Clip::TigerTracks | Clip::ShermanTracks | Clip::AbramsTracks => {
                ((tracks / 6.0).powf(0.7).min(1.2), 0.55 + 0.45 * tracks / TRACKS_SPEED)
            }
            Clip::Jet => {
                let venting = damage.map_or(0.0, |damage| damage.condition.venting() as f32);
                (dying.map_or(venting, Dying::jets), 1.0)
            }
            _ => {
                let burning = damage.is_some_and(|damage| damage.condition.on_fire()) as u32 as f32;
                (dying.map_or(burning * 0.7, Dying::flames), 1.0)
            }
        };
        // El motor tarda en apagarse y el fuego en crecer; nada cambia de golpe.
        hum.level += (level - hum.level) * (1.0 - (-dt * 6.0).exp());
        hum.pitch += (pitch.clamp(0.4, 2.0) - hum.pitch) * (1.0 - (-dt * 10.0).exp());

        let away = from_camera(&camera, place.transform_point(Vec3::Y));
        let gain = hum.clip.heard(away.length()) * hum.level;
        if gain < SILENCE {
            // Lo que no se oye no gasta procesador.
            hum.knobs = None;
            continue;
        }
        let hearing = hear(away, gain, hum.pitch);
        if hum.knobs.is_none() {
            let tape = library.tape(hum.clip, 0);
            hum.knobs = tape.map(|tape| desk.play(tape, true, hum.start, hearing));
        }
        if let Some(knobs) = &hum.knobs {
            knobs.set(hearing);
        }
    }
}

/// Lo que suena de fondo en la presentación.
#[derive(Default)]
struct Ambience {
    wind: Option<Arc<Knobs>>,
    engine: Option<Arc<Knobs>>,
    /// Los de los botones, mientras duran.
    blips: Vec<Arc<Knobs>>,
}

/// El menú: calla la partida, pone viento y un motor lejano en la presentación, y le da sonido a los botones.
fn play_menu(
    menu: Res<Menu>,
    desk: Res<Desk>,
    library: Res<Library>,
    mut blips: MessageReader<Blip>,
    mut ambience: Local<Ambience>,
) {
    // De frente y sin eco. Lo que se pide es el volumen en los dos oídos y hasta qué agudos llega.
    let ahead =
        |volume: f32, cutoff: f32, pitch: f32| Hearing { volume: [volume; 2], cutoff: [cutoff; 2], lag: 0.0, echo: 0.0, pitch };
    desk.set_game_volume(if menu.open() { 0.0 } else { 1.0 });
    let start = |clip, hearing| library.tape(clip, 0).map(|tape| desk.play_menu(tape, true, hearing));
    if menu.on_title() {
        ambience.wind = ambience.wind.take().or_else(|| start(Clip::Wind, ahead(0.20, 9_000.0, 1.0)));
        ambience.engine = ambience.engine.take().or_else(|| start(Clip::PanzerIdle, ahead(0.08, 520.0, 1.0)));
    } else {
        (ambience.wind, ambience.engine) = (None, None);
    }
    for blip in blips.read() {
        let (clip, hearing) = match blip {
            Blip::Move => (Clip::Tick, ahead(0.18, 1_400.0, 0.8)),
            Blip::Accept => (Clip::MagazineIn, ahead(0.26, 5_000.0, 1.0)),
            Blip::Back => (Clip::MagazineOut, ahead(0.20, 4_000.0, 1.0)),
        };
        if let Some(tape) = library.tape(clip, 0) {
            // Si se suelta la perilla, el sonido se corta.
            ambience.blips.retain(|knobs| !knobs.finished());
            ambience.blips.push(desk.play_menu(tape, false, hearing));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_comes_from_its_side_and_is_as_loud_from_every_direction() {
        for degrees in (0..360).step_by(15) {
            let direction = Quat::from_rotation_y((degrees as f32).to_radians()) * Vec3::NEG_Z;
            let Hearing { volume: [left, right], cutoff, lag, .. } = hear(direction * 120.0, 1.0, 1.0);
            assert!((left.hypot(right) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
            if direction.x.abs() > 0.2 {
                assert_eq!(right > left, direction.x > 0.0, "a {degrees}° suena del lado equivocado: {left} {right}");
                assert_eq!(cutoff[1] > cutoff[0], direction.x > 0.0);
                assert_eq!(lag > 0.0, direction.x > 0.0);
            }
        }
    }

    #[test]
    fn a_distant_sound_is_late_and_faint() {
        assert!(!has_arrived(12.4, 10.0, 850.0) && has_arrived(12.6, 10.0, 850.0));
        assert!(Clip::Clang.heard(200.0) < 0.5 * Clip::Clang.heard(10.0));
        let [close, far] = [10.0, 400.0].map(|distance| hear(Vec3::NEG_Z * distance, 1.0, 1.0));
        assert!(far.cutoff[0] < 0.2 * close.cutoff[0] && far.echo > 4.0 * close.echo);
        // Lo que importa para jugar se oye a la distancia del Sherman lejano.
        for clip in [Clip::Clang, Clip::Burst, Clip::Explosion] {
            assert!(clip.heard(850.0) > 3.0 * SILENCE, "{clip:?} no se oye de lejos");
        }
    }

    #[test]
    fn every_recording_exists() {
        for recording in &RECORDINGS {
            let near = (1..=recording.variants).map(|i| format!("{}_{i}.ogg", recording.file));
            for file in near.chain(recording.far.then(|| format!("{}_far.ogg", recording.file))) {
                let path = format!("{}/../../assets/audio/{file}", env!("CARGO_MANIFEST_DIR"));
                assert!(std::path::Path::new(&path).exists(), "falta {file}");
            }
            assert_eq!(RECORDINGS.iter().filter(|other| other.clip == recording.clip).count(), 1);
        }
    }

    #[test]
    fn every_round_has_its_sound() {
        for weapon in Model::ALL.into_iter().flat_map(Armament::weapons) {
            for round in &weapon.rounds {
                assert!(REPORTS.iter().any(|(name, _)| *name == round.name), "{} no suena", round.name);
            }
        }
    }

    #[test]
    fn the_engine_goes_from_idle_to_full_without_a_dip() {
        assert_eq!(engine_blend(600.0, PANZER_RPM), (1.0, 0.0));
        assert!(engine_blend(2600.0, PANZER_RPM).1 > 0.99);
        for rpm in (600..2600).step_by(50) {
            let (idle, run) = engine_blend(rpm as f32, PANZER_RPM);
            assert!((idle.hypot(run) - 1.0).abs() < 1e-3);
        }
    }
}
