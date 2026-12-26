//! Modo de captura, para revisar el aspecto sin tener que jugar.
//!
//! `--screenshot archivo.png [--view objetivo,giro,inclinación,distancia]...` abre la escena, guarda una imagen
//! por vista y cierra. Los ángulos van en grados; objetivo 0 es el jugador. Con varias vistas, agrega `-0`, `-1`… al nombre.
//!
//! Sin `--view` se ve lo mismo que en el juego, con indicadores, y `--interval` es la espera antes de la captura.
//!
//! `--drive acelerador,dirección,segundos` (repetible) maneja el tanque del jugador mientras se sacan las capturas.
//! `--place x,z,orientación` lo coloca en otro punto del mapa.
//! `--interval cuadros` cambia el tiempo entre vistas y `--colliders` dibuja las formas de choque.

use std::path::PathBuf;

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};

use crate::{
    camera::{FixedView, Orbit},
    controls::{self, Player},
    terrain::Terrain,
    vehicle::{Driver, VehicleState},
    world::Cast,
};

/// Cuadros de espera hasta que cargan las texturas y compilan los shaders.
const WARMUP_FRAMES: u32 = 420;
/// Cuadros entre vistas, para que converja el TAA.
const SETTLE_FRAMES: u32 = 90;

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
    pub colliders: bool,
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
            .add_systems(Update, run_captures)
            .add_systems(PreUpdate, scripted_drive.after(controls::drive))
            .add_systems(PostStartup, place_player);
    }
}

fn run_captures(
    mut commands: Commands,
    mut frame: Local<u32>,
    capture: Res<CapturePlugin>,
    diagnostics: Res<DiagnosticsStore>,
    cast: Res<Cast>,
    mut orbit: Single<&mut Orbit>,
) {
    let shots = capture.views.len().max(1);
    let elapsed = *frame;
    *frame += 1;
    let (index, phase) = match elapsed.checked_sub(WARMUP_FRAMES) {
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
    let last_frame = if index == 0 { WARMUP_FRAMES } else { capture.interval } - 1;
    // La cámara del juego no tiene vistas: tras la carga se espera un intervalo para verla en marcha.
    let skipped = capture.shows_game() as usize;
    if index >= skipped && index - skipped < shots && phase == last_frame {
        let index = index - skipped;
        if let Some(fps) = diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|fps| fps.average()) {
            info!("vista {index}: {fps:.0} fps");
        }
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

/// Maneja según el guion, desde que termina la carga.
fn scripted_drive(
    time: Res<Time>,
    capture: Res<CapturePlugin>,
    mut frame: Local<u32>,
    mut clock: Local<f32>,
    mut player: Query<(&mut Driver, &VehicleState, &Transform), With<Player>>,
) {
    *frame += 1;
    if *frame < WARMUP_FRAMES - 60 || capture.drive.is_empty() {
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
    *driver = Driver { throttle: step.x, steer: step.y, brake: 0.0 };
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
