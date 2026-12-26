//! Modo de captura, para revisar el aspecto sin tener que jugar.
//!
//! `--screenshot archivo.png [--view objetivo,giro,inclinación,distancia]...` abre la escena, guarda una imagen
//! por vista y cierra. Los ángulos van en grados. Con varias vistas, agrega `-0`, `-1`… al nombre.

use std::path::PathBuf;

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};

use crate::viewer::{Focus, Orbit};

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
}

impl CapturePlugin {
    pub fn from_args() -> Option<Self> {
        let args: Vec<String> = std::env::args().collect();
        let values = |flag: &'static str| args.windows(2).filter(move |pair| pair[0] == flag).map(|pair| pair[1].as_str());
        let path = values("--screenshot").next()?.into();
        Some(Self { path, views: values("--view").filter_map(parse_view).collect() })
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
        app.add_plugins(FrameTimeDiagnosticsPlugin::new(HISTORY)).insert_resource(self.clone()).add_systems(Update, run_captures);
    }
}

fn run_captures(
    mut commands: Commands,
    mut frame: Local<u32>,
    capture: Res<CapturePlugin>,
    diagnostics: Res<DiagnosticsStore>,
    mut focus: ResMut<Focus>,
    mut orbit: Single<&mut Orbit>,
) {
    let shots = capture.views.len().max(1);
    let elapsed = *frame;
    *frame += 1;
    let (index, phase) = match elapsed.checked_sub(WARMUP_FRAMES) {
        None => (0, elapsed),
        Some(after) => (1 + (after / SETTLE_FRAMES) as usize, after % SETTLE_FRAMES),
    };
    if phase == 0
        && let Some(view) = capture.views.get(index)
    {
        focus.current = view.target;
        **orbit = view.orbit;
    }
    let last_frame = if index == 0 { WARMUP_FRAMES } else { SETTLE_FRAMES } - 1;
    if index < shots && phase == last_frame {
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
