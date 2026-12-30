//! Editor de mapas de Tanquetta: genera terrenos, ubica los tanques y mide distancias. Los mapas se juegan con `--map`.
//!
//! `cargo run -p editor --release [-- mapa]`; sin mapa, abre el que se juega si no se pide otro.
//! Con `--screenshot archivo.ppm` guarda una imagen de la ventana y cierra; ver `scripted`.

mod canvas;
mod editor;
mod panels;
mod relief;
mod sky;
mod start;
#[cfg(test)]
mod tests;
mod theme;
mod trackpad;
mod view;

use std::path::PathBuf;

use common::Lang;
use eframe::egui::{self, ColorImage, ScreenshotCallback, ViewportBuilder, ViewportCommand, vec2};
use map::Map;

use editor::Editor;

struct App {
    editor: Editor,
    capture: Option<Capture>,
}

/// Modo de captura, para revisar el aspecto.
struct Capture {
    path: PathBuf,
    frame: u32,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.editor.ui(ui);
        if let Some(capture) = &mut self.capture {
            capture.frame += 1;
            ui.ctx().request_repaint();
            if capture.frame == 2 {
                scripted(&mut self.editor, ui.ctx());
            }
            if capture.frame == 30 {
                self.editor.leaving = true;
                let (path, ctx) = (capture.path.clone(), ui.ctx().clone());
                let done = move |image: std::sync::Arc<ColorImage>| {
                    let [width, height] = image.resolution();
                    let mut bytes = format!("P6 {width} {height} 255\n").into_bytes();
                    bytes.extend(image.pixels().iter().flat_map(|pixel| [pixel.r(), pixel.g(), pixel.b()]));
                    if let Err(error) = std::fs::write(&path, bytes) {
                        eprintln!("no se pudo guardar {}: {error}", path.display());
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                };
                ui.ctx().send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(done)));
            }
        }
    }
}

/// Opciones de las capturas: `--style relieve|satelite|pendientes`, `--look este,sur,escala`, `--select n` (0 es el jugador),
/// `--card n` abre la ficha de un tanque, `--measure x,z,x,z` y `--ring x,z,radio`, `--seed n` genera otro terreno, `--sky hora,nubes`, `--help-card`,
/// `--new` abre la ventanita del mapa nuevo,
/// `--save archivo` guarda el mapa, `--play` abre el juego y `--lang en|es` elige el idioma.
fn scripted(editor: &mut Editor, ctx: &egui::Context) {
    let args: Vec<String> = std::env::args().collect();
    let values = |flag: &str| args.windows(2).filter(|pair| pair[0] == flag).map(|pair| pair[1].clone()).collect::<Vec<_>>();
    let numbers = |flag: &str| -> Vec<Vec<f32>> {
        values(flag).iter().map(|text| text.split(',').filter_map(|part| part.trim().parse().ok()).collect()).collect()
    };
    let who = |n: f32| if n < 1.0 { map::Who::Player } else { map::Who::Enemy(n as usize - 1) };
    match values("--style").first().map(String::as_str) {
        Some("satelite") => editor.style = relief::Style::Satellite,
        Some("pendientes") => editor.style = relief::Style::Slopes,
        _ => {}
    }
    if let Some([seed]) = numbers("--seed").first().map(Vec::as_slice) {
        editor.map.land.reseed(*seed as u32);
    }
    if let Some([hour, clouds]) = numbers("--sky").first().map(Vec::as_slice) {
        (editor.map.sky.hour, editor.map.sky.clouds) = (*hour, *clouds);
    }
    if let Some([x, z, scale]) = numbers("--look").first().map(Vec::as_slice) {
        (editor.view.center, editor.view.scale, editor.view.whole) = (vec2(*x, *z), *scale, false);
    }
    for measure in numbers("--measure").iter().filter(|n| n.len() == 4) {
        let (from, to) = (vec2(measure[0], measure[1]), vec2(measure[2], measure[3]));
        editor.measures.push(editor::Measure { from, to, round: false });
    }
    for ring in numbers("--ring").iter().filter(|n| n.len() == 3) {
        let from = vec2(ring[0], ring[1]);
        editor.measures.push(editor::Measure { from, to: from + vec2(ring[2], 0.0), round: true });
    }
    if let Some([n]) = numbers("--select").first().map(Vec::as_slice) {
        editor.selected = Some(who(*n));
    }
    if let Some([n]) = numbers("--card").first().map(Vec::as_slice)
        && let Some(unit) = editor.map.unit(who(*n))
    {
        let at = editor.view.to_screen(unit.at.into());
        editor.open_card(editor::Card::Unit(who(*n)), at);
    }
    if let Some(path) = values("--save").first() {
        editor.save_to(ctx, std::path::Path::new(path));
    }
    if args.iter().any(|arg| arg == "--play") {
        editor.play(ctx);
    }
    editor.starting = args.iter().any(|arg| arg == "--new");
    editor.help = args.iter().any(|arg| arg == "--help-card");
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let forced = args.iter().position(|arg| arg == "--lang").and_then(|i| Lang::from_code(args.get(i + 1)?));
    let wanted = args.first().filter(|arg| !arg.starts_with('-'));
    let screenshot = args.iter().position(|arg| arg == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // Las capturas no dependen de lo que haya elegido quien usa el editor.
    let lang = forced.unwrap_or_else(|| if screenshot.is_some() { Lang::default() } else { Lang::saved() });
    let lang_file = if screenshot.is_some() { None } else { Lang::file() };
    let map = wanted.map_or_else(Map::usual, |name| Map::find(name)).unwrap_or_else(|error| {
        eprintln!("{}: {}", lang.of(("That map cannot be opened", "No se puede abrir ese mapa")), lang.read(&error));
        std::process::exit(1);
    });
    // Así, al guardar vuelve al mismo archivo.
    let path = wanted.map_or_else(map::usual_file, |name| {
        let inside = map::folder().join(format!("{}.ron", name.strip_suffix(".ron").unwrap_or(name)));
        [PathBuf::from(name), inside].into_iter().find(|path| path.is_file())
    });
    let capture = screenshot.map(|path| Capture { path, frame: 0 });
    let viewport = ViewportBuilder::default().with_inner_size([1440.0, 900.0]).with_min_inner_size([900.0, 560.0]);
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        // El menú que arma macOS cierra con ⌘Q sin avisar, y se perderían los cambios: sin él, ⌘Q lo atiende el editor.
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|builder| {
            winit::platform::macos::EventLoopBuilderExtMacOS::with_default_menu(builder, false);
        })),
        ..Default::default()
    };
    eframe::run_native(
        lang.of(editor::TITLE),
        options,
        Box::new(|creation| {
            theme::apply(&creation.egui_ctx);
            let mut editor = Editor::new(&creation.egui_ctx, map, path);
            (editor.lang, editor.lang_file) = (lang, lang_file);
            #[cfg(target_os = "macos")]
            editor.trackpad.listen(creation);
            Ok(Box::new(App { editor, capture }))
        }),
    )
}
