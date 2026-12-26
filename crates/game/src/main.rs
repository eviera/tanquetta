//! Tanquetta: punto de entrada del juego.

mod capture;
mod noise;
mod scatter;
mod tank;
mod terrain;
mod viewer;
mod world;

use bevy::{
    image::{ImageAddressMode, ImageFilterMode, ImageSamplerDescriptor},
    prelude::*,
    window::{PresentMode, WindowResolution},
};

fn main() {
    let capture = capture::CapturePlugin::from_args();
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Tanquetta".into(),
                    resolution: WindowResolution::new(1600, 900),
                    // Sin sincronización vertical, las capturas miden el rendimiento real.
                    present_mode: if capture.is_some() { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync },
                    ..default()
                }),
                ..default()
            })
            .set(ImagePlugin {
                // Repetición y filtrado anisotrópico para que el suelo no se empaste a lo lejos.
                default_sampler: ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    mag_filter: ImageFilterMode::Linear,
                    min_filter: ImageFilterMode::Linear,
                    mipmap_filter: ImageFilterMode::Linear,
                    anisotropy_clamp: 8,
                    ..default()
                },
            }),
    )
    .add_plugins((
        terrain::TerrainPlugin,
        scatter::ScatterPlugin,
        tank::TankPlugin,
        world::WorldPlugin,
        viewer::ViewerPlugin { show_help: capture.is_none() },
    ));
    if let Some(capture) = capture {
        app.add_plugins(capture);
    }
    app.run();
}
