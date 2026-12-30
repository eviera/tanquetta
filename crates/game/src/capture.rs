//! Modo de captura, para revisar el aspecto sin tener que jugar.
//!
//! `--screenshot archivo.png [--view objetivo,giro,inclinación,distancia]...` abre la escena, guarda una imagen
//! por vista y cierra. Los ángulos van en grados; objetivo 0 es el jugador. Con varias vistas, agrega `-0`, `-1`… al nombre.
//!
//! Sin `--view` se ve lo mismo que en el juego, con indicadores, y `--interval` es la espera antes de la captura.
//!
//! `--drive acelerador,dirección,segundos` (repetible) maneja el tanque del jugador mientras se sacan las capturas.
//! `--aim objetivo` apunta el cañón a otro tanque, `--look giro,inclinación` orienta la cámara del juego y
//! `--fire arma,segundos` mantiene el gatillo: 0, 1 y 2 son las municiones del cañón y 3 la ametralladora. Informa
//! cada impacto. `--doom objetivo,final` condena un tanque (0 explosión, 1 munición que arde, 2 incendio, 3 sin tripulación)
//! y `--incoming munición,cantidad` le tira al jugador desde adelante a la derecha. `--warmup cuadros` cambia la espera inicial.
//! `--seed número` cambia el azar, que en las capturas es fijo. `--sight distancia` entra a la mira, con 0 para la
//! distancia estimada. `--place x,z,orientación` lo coloca en otro punto del mapa.
//! `--break "motor,oruga izquierda"` le rompe esas piezas al jugador, por su nombre en `armor/*.ron`.
//! `--doom 9,final` condena a todos los que hay que destruir y `--restart cuadros` empieza de nuevo después de la carga.
//! Las capturas son mudas; `--sound` las deja sonar y `--record archivo` guarda lo que saldría por los
//! parlantes: muestras `f32` sueltas, en estéreo.
//! `--graphics nivel` usa ese nivel gráfico (medio, alto o ultra) y `--switch veces` lo cambia en plena partida.
//! `--sky hora,nubes,luna` cambia el cielo del mapa: hora de 0 a 24, nubes de 0 a 100 y la luna como en los archivos (`Full`, `None`…).
//! `--sun rumbo,altura,exposición` pone el sol en otro lado, en grados: así se sacó la imagen de la presentación.
//! `--menu` empieza en la presentación y `--keys cuadro:tecla,cuadro:tecla` aprieta teclas, con los nombres de Bevy.
//! `--player modelo` le da otro tanque al jugador: `PanzerII`, `Tiger`, `Sherman` o `Abrams`.
//! `--truce` deja a los enemigos sin ver al jugador, para mirar algo con calma.
//! `--interval cuadros` cambia el tiempo entre vistas y `--colliders` dibuja las formas de choque.

use std::path::PathBuf;

use armor::{Fate, Kind};
use ballistics::Shot;
use bevy::{
    camera::Exposure,
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    input::InputSystems,
    math::DVec3,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};

use map::{Model, Sky};

use crate::{
    ai::Lookout,
    audio::{Recorder, Speakers},
    camera::{self, FixedView, Orbit},
    controls::{self, CameraInput, Player},
    damage::{Damage, Dying, TankHit},
    graphics::ApplyGraphics,
    mission::Objective,
    sight::Sight,
    sky::{Daylight, LightUp, Star},
    terrain::Terrain,
    vehicle::{Driver, Turret, VehicleState},
    weapons::{Armament, Dice, Impact, Projectile, Trigger},
    world::{Cast, Restart, Scenario},
};

/// Cuadros de espera hasta que cargan las texturas y compilan los shaders.
const WARMUP_FRAMES: u32 = 420;
/// Cuadros entre vistas, para que converja el TAA.
const SETTLE_FRAMES: u32 = 90;

/// En `--doom`, todos los que hay que destruir para ganar.
const ALL: usize = 9;
/// Cuadros que se promedian para informar el rendimiento.
const HISTORY: usize = 200;

#[derive(Clone, Copy)]
struct View {
    target: usize,
    orbit: Orbit,
}

#[derive(Resource, Clone)]
pub struct CapturePlugin {
    path: PathBuf,
    views: Vec<View>,
    /// (acelerador, dirección, segundos)
    drive: Vec<Vec3>,
    /// Dónde empieza el jugador: (x, z, orientación en grados).
    place: Option<Vec3>,
    interval: u32,
    warmup: u32,
    aim: Option<usize>,
    look: Option<Vec2>,
    /// Tanque condenado y de qué manera.
    doom: Option<(usize, usize)>,
    /// Tiros que recibe el jugador, para ver las marcas: (munición, cantidad).
    incoming: Option<(usize, u32)>,
    /// Piezas del jugador que se rompen al terminar la carga, por su nombre en los datos.
    broken: Vec<String>,
    fire: Option<(usize, f32)>,
    seed: Option<u64>,
    /// Empieza de nuevo tantos cuadros después de la carga.
    restart: Option<u32>,
    /// Se oye. Sin esto, las capturas son mudas.
    sound: bool,
    /// Archivo donde se guarda lo que habría salido por los parlantes, aunque sea muda.
    record: Option<(PathBuf, Recorder)>,
    /// Entra a la mira con esta distancia; 0 deja la estimada.
    sight: Option<f32>,
    pub colliders: bool,
    truce: bool,
    pub menu: bool,
    /// Teclas que se aprietan, y en qué cuadro.
    keys: Vec<(u32, KeyCode)>,
    /// Cielo, en vez del que tiene el mapa.
    pub sky: Option<Sky>,
    /// Tanque del jugador, en vez del que dice el mapa.
    pub player: Option<Model>,
    /// (rumbo del sol, altura, exposición)
    sun: Option<Vec3>,
    /// Nivel gráfico; sin esto, el normal.
    pub graphics: Option<String>,
    /// Idioma, `en` o `es`; sin esto, inglés.
    pub lang: Option<String>,
    /// Veces que se aprieta la tecla que cambia el nivel gráfico, una por segundo.
    switch: u32,
}

impl CapturePlugin {
    pub fn from_args() -> Option<Self> {
        let args: Vec<String> = std::env::args().collect();
        let values = |flag: &'static str| args.windows(2).filter(move |pair| pair[0] == flag).map(|pair| pair[1].as_str());
        let path = values("--screenshot").next()?.into();
        let numbers = |text: &str| -> Vec<f32> { text.split(',').filter_map(|part| part.trim().parse().ok()).collect() };
        Some(Self {
            path,
            views: values("--view").filter_map(parse_view).collect(),
            drive: values("--drive").map(numbers).filter(|n| n.len() == 3).map(|n| Vec3::new(n[0], n[1], n[2])).collect(),
            place: values("--place").map(numbers).find(|n| n.len() == 3).map(|n| Vec3::new(n[0], n[1], n[2])),
            interval: values("--interval").next().and_then(|text| text.parse().ok()).unwrap_or(SETTLE_FRAMES).max(2),
            warmup: values("--warmup").next().and_then(|text| text.parse().ok()).unwrap_or(WARMUP_FRAMES).max(90),
            aim: values("--aim").next().and_then(|text| text.parse().ok()),
            look: values("--look").map(numbers).find(|n| n.len() == 2).map(|n| Vec2::new(n[0], n[1])),
            doom: values("--doom").map(numbers).find(|n| n.len() == 2).map(|n| (n[0] as usize, n[1] as usize)),
            incoming: values("--incoming").map(numbers).find(|n| n.len() == 2).map(|n| (n[0] as usize, n[1] as u32)),
            broken: values("--break").flat_map(|text| text.split(',').map(Into::into)).collect(),
            sight: values("--sight").find_map(|text| text.parse().ok()),
            restart: values("--restart").find_map(|text| text.parse().ok()),
            seed: values("--seed").find_map(|text| text.parse().ok()),
            fire: values("--fire").map(numbers).find(|n| n.len() == 2).map(|n| (n[0] as usize, n[1])),
            record: values("--record").next().map(|path| (path.into(), Recorder::default())),
            sound: args.iter().any(|arg| arg == "--sound"),
            graphics: values("--graphics").next().map(Into::into),
            lang: values("--lang").next().map(Into::into),
            sky: values("--sky").find_map(parse_sky),
            player: values("--player").find_map(|text| ron::from_str(text).ok()),
            sun: values("--sun").map(numbers).find(|n| n.len() == 3).map(|n| Vec3::new(n[0], n[1], n[2])),
            switch: values("--switch").find_map(|text| text.parse().ok()).unwrap_or_default(),
            menu: args.iter().any(|arg| arg == "--menu"),
            keys: values("--keys").flat_map(|text| text.split(',').filter_map(parse_key)).collect(),
            truce: args.iter().any(|arg| arg == "--truce"),
            colliders: args.iter().any(|arg| arg == "--colliders"),
        })
    }

    /// Sin vistas fijas, la captura muestra lo mismo que ve el jugador.
    pub fn shows_game(&self) -> bool {
        self.views.is_empty()
    }

    fn file(&self, index: usize) -> PathBuf {
        if self.views.len() < 2 {
            return self.path.clone();
        }
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        self.path.with_file_name(format!("{stem}-{index}.png"))
    }
}

fn parse_key(text: &str) -> Option<(u32, KeyCode)> {
    let (frame, name) = text.split_once(':')?;
    let known = [
        KeyCode::Enter,
        KeyCode::Escape,
        KeyCode::Tab,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::Space,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyZ,
        KeyCode::KeyF,
        KeyCode::KeyH,
        KeyCode::KeyG,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyT,
        KeyCode::F5,
    ];
    Some((frame.trim().parse().ok()?, known.into_iter().find(|key| format!("{key:?}") == name.trim())?))
}

fn parse_sky(text: &str) -> Option<Sky> {
    let mut parts = text.split(',').map(str::trim);
    let (hour, clouds) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(Sky { hour, clouds, moon: ron::from_str(parts.next()?).ok()?, ..default() })
}

fn parse_view(text: &str) -> Option<View> {
    let mut numbers = text.split(',').map(|part| part.trim().parse::<f32>().ok());
    let mut next = || numbers.next().flatten();
    Some(View {
        target: next()? as usize,
        orbit: Orbit { yaw: next()?.to_radians(), pitch: next()?.to_radians(), distance: next()? },
    })
}

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::new(HISTORY))
            .insert_resource(self.clone())
            .insert_resource(Speakers {
                volume: self.sound as u32 as f32,
                recorder: self.record.as_ref().map(|(_, tape)| tape.clone()),
            })
            .add_systems(Last, save_recording.run_if(on_message::<AppExit>))
            .add_systems(Update, run_captures)
            .add_systems(PreUpdate, scripted_drive.after(controls::drive))
            .add_systems(PreUpdate, scripted_fire.after(controls::shoot))
            .add_systems(
                Update,
                (aim_at_target.after(camera::aim), report_impacts, doom, break_parts, incoming, scripted_restart),
            )
            .add_systems(PreUpdate, scripted_sight.after(controls::shoot))
            .add_systems(PreUpdate, scripted_keys.after(InputSystems).before(controls::drive))
            .add_systems(PreUpdate, scripted_switch.after(InputSystems).before(ApplyGraphics))
            .add_systems(PostStartup, place_player)
            .add_systems(PreUpdate, place_sun.after(LightUp).run_if(resource_changed::<Scenario>));
        if self.truce {
            app.add_systems(PreUpdate, |mut crews: Query<&mut Lookout>| crews.iter_mut().for_each(|mut crew| crew.forget()));
        }
        if let Some(seed) = self.seed {
            app.insert_resource(Dice(seed));
        }
    }
}

fn save_recording(capture: Res<CapturePlugin>) {
    let Some((path, tape)) = &capture.record else { return };
    let Ok(samples) = tape.lock() else { return };
    let bytes: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
    if let Err(error) = std::fs::write(path, bytes) {
        error!("no se pudo guardar {}: {error}", path.display());
    }
}

fn run_captures(
    mut commands: Commands,
    mut frame: Local<u32>,
    capture: Res<CapturePlugin>,
    diagnostics: Res<DiagnosticsStore>,
    cast: Res<Cast>,
    mut orbit: Single<&mut Orbit>,
    eye: Single<&GlobalTransform, With<Orbit>>,
) {
    let shots = capture.views.len().max(1);
    let elapsed = *frame;
    *frame += 1;
    let (index, phase) = match elapsed.checked_sub(capture.warmup) {
        None => (0, elapsed),
        Some(after) => (1 + (after / capture.interval) as usize, after % capture.interval),
    };
    if phase == 0
        && let Some(view) = capture.views.get(index)
    {
        if let Some(&target) = cast.0.get(view.target) {
            commands.insert_resource(FixedView(target));
        }
        **orbit = view.orbit;
    }
    let last_frame = if index == 0 { capture.warmup } else { capture.interval } - 1;
    // La cámara del juego no tiene vistas: tras la carga se espera un intervalo para verla en marcha.
    let skipped = capture.shows_game() as usize;
    if index >= skipped && index - skipped < shots && phase == last_frame {
        let index = index - skipped;
        if let Some(fps) = diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|fps| fps.average()) {
            info!("vista {index}: {fps:.0} fps");
        }
        let (pitch, heading) = map::sky::bearing(*eye.forward());
        info!("cámara: rumbo {heading:.2}, inclinación {pitch:.2}");
        let mut shot = commands.spawn(Screenshot::primary_window());
        shot.observe(save_to_disk(capture.file(index)));
        if index == shots - 1 {
            shot.observe(|_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            });
        }
    }
}

fn place_player(capture: Res<CapturePlugin>, terrain: Res<Terrain>, mut player: Query<&mut Transform, With<Player>>) {
    if let (Some(place), Ok(mut transform)) = (capture.place, player.single_mut()) {
        *transform = terrain.resting_transform(place.x, place.y, place.z.to_radians(), 1.4);
    }
}

fn place_sun(
    capture: Res<CapturePlugin>,
    mut lights: Query<(&Star, &mut Transform)>,
    mut daylight: ResMut<Daylight>,
    mut exposure: Single<&mut Exposure, With<Orbit>>,
) {
    let Some(sun) = capture.sun else { return };
    let away = Quat::from_euler(EulerRot::YXZ, -sun.x.to_radians(), sun.y.to_radians(), 0.0) * Vec3::NEG_Z;
    for (_, mut light) in lights.iter_mut().filter(|(star, _)| **star == Star::Sun) {
        *light = Transform::from_translation(away).looking_at(Vec3::ZERO, Vec3::Y);
    }
    daylight.key = away;
    exposure.ev100 = sun.z;
}

/// Mantiene el gatillo desde que termina la carga.
fn scripted_fire(
    time: Res<Time>,
    capture: Res<CapturePlugin>,
    mut frame: Local<u32>,
    mut clock: Local<f32>,
    mut player: Query<&mut Trigger, With<Player>>,
) {
    let (Some((round, seconds)), Ok(mut trigger)) = (capture.fire, player.single_mut()) else { return };
    *frame += 1;
    if *frame == 2 {
        trigger.select = Some(round);
    }
    if *frame > capture.warmup {
        *clock += time.delta_secs();
        let pulled = *clock < seconds;
        trigger.main = pulled;
    }
}

/// Entra a la mira un rato antes de la primera captura, cuando la torreta ya apunta.
fn scripted_sight(capture: Res<CapturePlugin>, mut frame: Local<u32>, mut input: ResMut<CameraInput>, mut sight: ResMut<Sight>) {
    let Some(range) = capture.sight else { return };
    *frame += 1;
    input.sight |= *frame == capture.warmup - 60;
    if *frame > capture.warmup - 60 && range > 0.0 {
        sight.range = range;
    }
}

fn aim_at_target(
    capture: Res<CapturePlugin>,
    sight: Res<Sight>,
    cast: Res<Cast>,
    places: Query<&Transform, Without<Orbit>>,
    mut orbit: Single<&mut Orbit>,
    mut player: Query<&mut Turret, With<Player>>,
) {
    if sight.active {
        return;
    }
    if let Some(look) = capture.look {
        (orbit.yaw, orbit.pitch) = (look.x.to_radians(), look.y.to_radians());
    }
    if let (Some(target), Ok(mut turret)) = (capture.aim, player.single_mut())
        && let Some(place) = cast.0.get(target).and_then(|&tank| places.get(tank).ok())
    {
        turret.target = Some(place.translation + Vec3::Y * 1.3);
    }
}

fn doom(
    mut commands: Commands,
    capture: Res<CapturePlugin>,
    cast: Res<Cast>,
    mut frame: Local<u32>,
    objectives: Query<Entity, With<Objective>>,
    mut tanks: Query<&mut Damage>,
) {
    *frame += 1;
    let Some((target, fate)) = capture.doom.filter(|_| *frame == capture.warmup) else { return };
    let fate = [Fate::Explosion, Fate::CookOff, Fate::Burn, Fate::KnockedOut][fate];
    let doomed =
        if target == ALL { objectives.iter().collect() } else { cast.0.get(target).copied().into_iter().collect::<Vec<_>>() };
    for tank in doomed {
        if let Ok(mut damage) = tanks.get_mut(tank) {
            damage.condition.doom(fate);
            commands.entity(tank).insert(Dying::new(fate));
        }
    }
}

/// Rompe piezas del tanque del jugador.
fn break_parts(
    capture: Res<CapturePlugin>,
    mut frame: Local<u32>,
    mut hits: MessageWriter<TankHit>,
    mut player: Single<(Entity, &mut Damage), With<Player>>,
) {
    *frame += 1;
    if *frame != capture.warmup || capture.broken.is_empty() {
        return;
    }
    let (tank, damage) = &mut *player;
    let Damage { armor, condition } = &mut **damage;
    for (part, health) in armor.components.iter().zip(&mut condition.health) {
        if capture.broken.contains(&part.name) {
            *health = 0.0;
            // A las orugas, además, les faltan los eslabones de donde les pegaron.
            if let Kind::Track(side) = part.kind {
                hits.write(TankHit { tank: *tank, text: part.name.clone(), broken_track: Some((side, Vec3::Y * 0.9)) });
            }
        }
    }
}

/// Cambia de nivel gráfico durante la carga, para que en la primera captura ya esté asentado.
fn scripted_switch(capture: Res<CapturePlugin>, mut frame: Local<u32>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    *frame += 1;
    let due = frame.checked_sub(150).is_some_and(|f| f.is_multiple_of(60) && f / 60 < capture.switch);
    if due {
        keys.press(KeyCode::KeyG);
    } else if capture.switch > 0 {
        keys.release(KeyCode::KeyG);
    }
}

/// Aprieta cada tecla durante unos cuadros.
fn scripted_keys(capture: Res<CapturePlugin>, mut frame: Local<u32>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    *frame += 1;
    for &(due, key) in &capture.keys {
        if *frame == due {
            keys.press(key);
        } else if *frame == due + 12 {
            keys.release(key);
        }
    }
}

fn scripted_restart(capture: Res<CapturePlugin>, mut frame: Local<u32>, mut restart: MessageWriter<Restart>) {
    *frame += 1;
    if capture.restart.is_some_and(|after| *frame == capture.warmup + after) {
        restart.write(Restart);
    }
}

fn incoming(
    mut commands: Commands,
    capture: Res<CapturePlugin>,
    cast: Res<Cast>,
    mut frame: Local<u32>,
    mut dice: Local<Dice>,
    player: Single<(&Transform, &Armament), With<Player>>,
) {
    *frame += 1;
    let Some((round, count)) = capture.incoming else { return };
    let due = frame.checked_sub(capture.warmup).is_some_and(|f| f.is_multiple_of(4) && f / 4 < count);
    if !due {
        return;
    }
    let (place, armament) = *player;
    let shells = armament.cannon.weapon.rounds.len();
    let gun = if round < shells { &armament.cannon } else { &armament.coaxial };
    let index = if round < shells { round } else { 0 };
    let spot = place.transform_point(Vec3::new(dice.range(-0.8, 0.8), dice.range(0.5, 1.9), dice.range(-1.8, 1.6)));
    let muzzle = place.transform_point(Vec3::new(45.0, 4.0, -38.0));
    let ammunition = &gun.weapon.rounds[index];
    let shot = Shot::fire(ammunition, muzzle.as_dvec3(), (spot - muzzle).as_dvec3(), DVec3::ZERO);
    commands.spawn(Projectile::new(
        cast.0.get(1).copied().unwrap_or(cast.0[0]),
        ammunition,
        gun.penetrator(index),
        shot,
        true,
        0.5,
    ));
}

fn report_impacts(mut impacts: MessageReader<Impact>) {
    for impact in impacts.read() {
        info!(
            "impacto en {:?} a {:.0} m y {:.2} s, {:.0} m/s, en {:.2}{}",
            impact.surface,
            impact.travelled,
            impact.time,
            impact.velocity.length(),
            impact.point,
            impact.report.as_ref().map_or(String::new(), |report| format!(
                ", {:?} {} {:.0}° ({:.0} de {:.0} mm) {:?}",
                report.verdict, report.plate, report.angle, report.capacity, report.effective, report.damage
            ))
        );
    }
}

/// Maneja según el guion, desde que termina la carga.
fn scripted_drive(
    time: Res<Time>,
    capture: Res<CapturePlugin>,
    mut frame: Local<u32>,
    mut clock: Local<f32>,
    mut player: Query<(&mut Driver, &VehicleState, &Transform), With<Player>>,
) {
    *frame += 1;
    if *frame < capture.warmup - 60 || capture.drive.is_empty() {
        return;
    }
    let before = *clock;
    *clock += time.delta_secs();
    let mut end = 0.0;
    let step = capture.drive.iter().find(|step| {
        end += step.z;
        *clock < end
    });
    let Ok((mut driver, state, transform)) = player.single_mut() else { return };
    let step = step.copied().unwrap_or_default();
    *driver = Driver { throttle: step.x, steer: step.y };
    if before.floor() != clock.floor() {
        info!(
            "{:.0} s: {:.1} km/h marcha {} en {:.1}",
            *clock,
            state.motion.speed * 3.6,
            state.drivetrain.gear,
            transform.translation
        );
    }
}
