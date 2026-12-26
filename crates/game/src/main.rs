//! Tanquetta: punto de entrada del juego.

mod capture;
mod input_probe;
mod terrain;
mod world;

use bevy::{prelude::*, window::WindowResolution};

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Tanquetta".into(),
            resolution: WindowResolution::new(1600, 900),
            ..default()
        }),
        ..default()
    }))
    .add_plugins((world::WorldPlugin, input_probe::InputProbePlugin));

    if let Some(path) = capture::path_from_args() {
        app.add_plugins(capture::CapturePlugin { path });
    }
    app.run();
}
