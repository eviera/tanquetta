//! Con qué arranca un mapa nuevo: una ventanita con una foto de cada lugar. Es solo el punto de partida: el paisaje y el pueblo se
//! cambian después en el panel, como todo lo demás.

use std::{fs::File, io::BufReader, path::Path};

use common::Pair;
use eframe::egui::{
    self, Align2, Color32, ColorImage, Context, FontId, Id, Key, Modal, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2, vec2,
};
use map::{Climate, EDGE, Land, Map, Shape, Town};

use crate::{
    editor::{Editor, Request},
    theme::{ACCENT, DIM, LINE, TEXT},
    view::bearing,
};

/// Los lugares que se ofrecen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Desert,
    Town,
    Countryside,
}

impl Setting {
    pub const ALL: [Self; 3] = [Self::Desert, Self::Town, Self::Countryside];

    fn label(self) -> Pair {
        match self {
            Self::Desert => ("Desert", "Desierto"),
            Self::Town => ("Second World War town", "Pueblo de la Segunda Guerra"),
            Self::Countryside => ("Green countryside", "Campo verde"),
        }
    }

    fn detail(self) -> Pair {
        match self {
            Self::Desert => ("Tunisia, 1943: sand, rocks\nand prickly pears", "Túnez, 1943: arena, rocas\ny chumberas"),
            Self::Town => (
                "Normandy, 1944: streets, houses\nand highways across the fields",
                "Normandía, 1944: calles, casas\ny carreteras entre los campos",
            ),
            Self::Countryside => (
                "Normandy, 1944: fields, hedges\nand trees, with no houses",
                "Normandía, 1944: lotes, setos\ny árboles, sin casas",
            ),
        }
    }

    /// Nombre de su foto, en `assets/textures/editor`.
    fn picture(self) -> &'static str {
        match self {
            Self::Desert => "desert",
            Self::Town => "town",
            Self::Countryside => "countryside",
        }
    }

    /// Deja el terreno de este mapa como corresponde y al jugador en un lugar donde se pueda empezar.
    pub fn apply(self, map: &mut Map) {
        let seed = map.land.seed;
        let green = self != Self::Desert;
        map.land.climate = if green { Climate::Countryside } else { Climate::Desert };
        // En Normandía no hay montañas, apenas lomas.
        map.land.mountains = if green { 0.35 } else { Land::default().mountains };
        map.land.town = (self == Self::Town).then(|| {
            // Un giro cualquiera, para que las calles no queden siempre de norte a sur.
            Town { seed: seed % 1000, turn: (seed / 7 % 90) as f32, ..Town::default() }
        });
        map.settle();
        if self == Self::Town {
            (map.player.at, map.player.heading) = on_the_road(&map.land);
        }
    }
}

/// Un lugar sobre una carretera, afuera del pueblo y mirando hacia él.
fn on_the_road(land: &Land) -> ((f32, f32), f32) {
    let shape = Shape::new(land.clone());
    // Un punto cada 5 metros, contando desde las últimas casas. Se queda con la carretera que tenga más lugar dentro del mapa.
    let spots = shape.roads().lines().iter().filter_map(|line| {
        let last = line.iter().take(56).take_while(|at| at.abs().max_element() < EDGE - 60.0).count().checked_sub(1)?;
        let point = |index: usize| Vec2::new(line[index].x, line[index].y);
        (last > 0).then(|| (last, point(last), point(last - 1)))
    });
    let Some((_, at, next)) = spots.max_by_key(|spot| spot.0) else { return ((0.0, 0.0), 0.0) };
    ((at.x.round(), at.y.round()), bearing(at, next).round())
}

/// Tamaño de cada tarjeta y de su foto.
const CARD: Vec2 = vec2(250.0, 206.0);
const PICTURE: f32 = 125.0;

/// Las fotos, que se leen al abrir la ventanita por primera vez. Si falta alguna, su tarjeta queda sin foto.
#[derive(Default)]
pub struct Pictures(Option<Vec<Option<TextureHandle>>>);

impl Pictures {
    fn get(&mut self, ctx: &Context) -> &[Option<TextureHandle>] {
        self.0.get_or_insert_with(|| {
            let root = map::folder().parent().map(Path::to_path_buf).unwrap_or_default();
            let load = |setting: Setting| {
                let file = root.join("assets/textures/editor").join(setting.picture()).with_extension("png");
                let image = read(&file).inspect_err(|error| eprintln!("{}: {error}", file.display())).ok()?;
                Some(ctx.load_texture(setting.picture(), image, TextureOptions::LINEAR))
            };
            Setting::ALL.map(load).into()
        })
    }
}

fn read(file: &Path) -> Result<ColorImage, Box<dyn std::error::Error>> {
    let mut reader = png::Decoder::new(BufReader::new(File::open(file)?)).read_info()?;
    let mut colors = vec![0; reader.output_buffer_size().ok_or("demasiado grande")?];
    let info = reader.next_frame(&mut colors)?;
    if info.color_type != png::ColorType::Rgb {
        return Err("tiene que ser RGB".into());
    }
    Ok(ColorImage::from_rgb([info.width as usize, info.height as usize], &colors[..info.buffer_size()]))
}

/// La ventanita, si está abierta.
pub fn show(editor: &mut Editor, ctx: &Context) {
    // Mientras pregunta por los cambios sin guardar, espera atrás.
    if !editor.starting || editor.asking.is_some() {
        return;
    }
    let lang = editor.lang;
    let mut chosen = None;
    let pictures = editor.pictures.get(ctx).to_vec();
    let modal = Modal::new(Id::unique("mapa nuevo")).show(ctx, |ui| {
        ui.set_width(CARD.x * 3.0 + 24.0);
        ui.label(RichText::new(lang.of(("Where is the new map?", "¿Dónde es el mapa nuevo?"))).strong().size(16.0).color(ACCENT));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (setting, picture) in Setting::ALL.into_iter().zip(&pictures) {
                if card(ui, lang.of(setting.label()), lang.of(setting.detail()), picture.as_ref()) {
                    chosen = Some(setting);
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.weak(lang.of((
                "The terrain is random. Everything can be changed later, in the panel on the right.",
                "El terreno sale al azar. Todo se puede cambiar después, en el panel de la derecha.",
            )));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.button(lang.of(("Cancel", "Cancelar"))).clicked()
            })
            .inner
        })
        .inner
    });
    // Con el teclado: 1, 2 y 3.
    for (key, setting) in [Key::Num1, Key::Num2, Key::Num3].into_iter().zip(Setting::ALL) {
        if ctx.input(|input| input.key_pressed(key)) {
            chosen = Some(setting);
        }
    }
    if let Some(setting) = chosen {
        editor.request(ctx, Request::New(setting));
    } else if modal.inner || modal.should_close() {
        editor.starting = false;
    }
}

/// Una tarjeta con su foto. Devuelve si le hicieron clic.
fn card(ui: &mut Ui, title: &str, detail: &str, picture: Option<&TextureHandle>) -> bool {
    let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
    let lit = response.hovered();
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, if lit { Color32::from_rgb(56, 78, 96) } else { Color32::from_rgb(45, 60, 74) });
    let frame = Rect::from_min_size(rect.min, vec2(rect.width(), PICTURE));
    if let Some(picture) = picture {
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(picture.id(), frame, whole, Color32::WHITE);
    }
    let text = frame.left_bottom() + vec2(12.0, 10.0);
    painter.text(text, Align2::LEFT_TOP, title, FontId::proportional(15.0), if lit { ACCENT } else { TEXT });
    painter.text(text + vec2(0.0, 23.0), Align2::LEFT_TOP, detail, FontId::proportional(13.0), DIM);
    let edge = if lit { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, LINE) };
    painter.rect_stroke(rect, 4.0, edge, StrokeKind::Outside);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
