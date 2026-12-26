//! Modo de captura: `--screenshot archivo.png` abre la escena, guarda una imagen y cierra.
//! Sirve para revisar el aspecto sin tener que jugar.

use std::path::PathBuf;

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};

/// Cuadros de espera para que terminen de compilar los shaders y converja el TAA.
const WARMUP_FRAMES: u32 = 240;

pub struct CapturePlugin {
    pub path: PathBuf,
}

#[derive(Resource)]
struct CapturePath(PathBuf);

/// Devuelve la ruta que sigue a `--screenshot`, si se pasó.
pub fn path_from_args() -> Option<PathBuf> {
    let mut args = std::env::args().skip_while(|arg| arg != "--screenshot");
    args.next()?;
    args.next().map(PathBuf::from)
}

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(CapturePath(self.path.clone()))
            .add_systems(Update, capture_after_warmup);
    }
}

fn capture_after_warmup(mut commands: Commands, mut frame: Local<u32>, path: Res<CapturePath>) {
    *frame += 1;
    if *frame == WARMUP_FRAMES {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.0.clone()))
            .observe(
                |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                    exit.write(AppExit::Success);
                },
            );
    }
}
