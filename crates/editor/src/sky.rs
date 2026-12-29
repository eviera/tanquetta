//! El cielo del mapa: hora, nubes y luna, con un dibujo de cómo queda.

use common::Lang;
use eframe::egui::{
    Align2, Color32, ComboBox, FontId, Grid, Mesh, Painter, Pos2, Rect, Sense, Shape, Slider, Stroke, StrokeKind, Ui, pos2, vec2,
};
use map::{Climate, Moon, Sky, sky::bearing, smoothstep};

use crate::{
    editor::Editor,
    panels::title,
    theme::{DIM, LINE},
};

/// Alto del dibujo, y grados de altura que abarca.
const HEIGHT: f32 = 92.0;
const TOP: f32 = 90.0;

pub fn section(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
    title(ui, lang.of(("SKY", "CIELO")));
    preview(ui, &editor.map.sky, lang);
    let sky = &mut editor.map.sky;
    Grid::new("cielo").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.spacing_mut().slider_width = 118.0;
        ui.label(lang.of(("Time", "Hora")));
        let slider = Slider::new(&mut sky.hour, 0.0..=23.75).step_by(0.25);
        let slider = slider.custom_formatter(|hour, _| clock(hour as f32)).custom_parser(|text| read_clock(text).map(f64::from));
        ui.add(slider).on_hover_text(lang.of(match sky.climate {
            Climate::Desert => (
                "Tunisian time on 14 February 1943, the day the battle of Sidi Bou Zid began. It does not advance during the game.",
                "Hora de Túnez del 14 de febrero de 1943, el día en que empezó la batalla de Sidi Bou Zid. No avanza durante la partida.",
            ),
            Climate::Countryside => (
                "Time in Normandy on 10 June 1944, a few days after the landings. It does not advance during the game.",
                "Hora de Normandía del 10 de junio de 1944, a los pocos días del desembarco. No avanza durante la partida.",
            ),
        }));
        ui.end_row();
        ui.label(lang.of(("Clouds", "Nubes")));
        ui.add(Slider::new(&mut sky.clouds, 0.0..=100.0).step_by(5.0).fixed_decimals(0).suffix(lang.of(("%", " %"))));
        ui.end_row();
        ui.label(lang.of(("Moon", "Luna")));
        ComboBox::from_id_salt("luna").width(150.0).selected_text(lang.of(sky.moon.label())).show_ui(ui, |ui| {
            for moon in Moon::ALL {
                ui.selectable_value(&mut sky.moon, moon, lang.of(moon.label()));
            }
        });
        ui.end_row();
    });
    ui.weak(summary(sky, lang));
}

/// «14:45».
fn clock(hour: f32) -> String {
    let minutes = (hour * 60.0).round() as u32 % (24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Entiende «14:45», «14.75» y «14».
fn read_clock(text: &str) -> Option<f32> {
    let hour = match text.trim().split_once(':') {
        Some((hours, minutes)) => hours.parse::<f32>().ok()? + minutes.parse::<f32>().ok()? / 60.0,
        None => text.trim().replace(',', ".").parse().ok()?,
    };
    (0.0..24.0).contains(&hour).then_some(hour)
}

fn point(heading: f32, lang: Lang) -> &'static str {
    let english = ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"];
    let spanish = ["norte", "noreste", "este", "sureste", "sur", "suroeste", "oeste", "noroeste"];
    let i = (heading / 45.0).round() as usize % 8;
    lang.of((english[i], spanish[i]))
}

/// Qué se va a ver, en una o dos frases.
fn summary(sky: &Sky, lang: Lang) -> String {
    let (height, heading) = bearing(sky.sun());
    let (rise, set) = sky.sunrise_and_sunset();
    let light = if height > 6.0 {
        lang.of(("Day", "Día"))
    } else if height > -0.8 {
        lang.of(("Low sun", "Sol bajo"))
    } else if height > -11.0 && sky.hour < 12.0 {
        lang.of(("Dawn", "Amanecer"))
    } else if height > -11.0 {
        lang.of(("Dusk", "Anochecer"))
    } else {
        lang.of(("Night", "Noche"))
    };
    let clouds = match sky.clouds {
        c if c < 2.5 => lang.of(("clear sky", "cielo despejado")),
        c if c < 45.0 => lang.of(("scattered clouds", "nubes dispersas")),
        c if c < 75.0 => lang.of(("cloudy", "nublado")),
        c if c < 95.0 => lang.of(("very cloudy", "muy nublado")),
        _ => lang.of(("grey, overcast sky", "cielo gris, todo cubierto")),
    };
    let mut text = format!("{light}, {clouds}. ");
    if height > -0.8 {
        let point = point(heading, lang);
        text += &match lang {
            Lang::English => format!("Sun {height:.0}° high, in the {point}."),
            Lang::Spanish => format!("Sol a {height:.0}° de altura, al {point}."),
        };
    } else {
        text += &match sky.moon {
            Moon::Random => lang.of(("The moon will be different in each game.", "La luna va a cambiar en cada partida.")).into(),
            Moon::None | Moon::New => lang.of(("Only the stars give light.", "Alumbran solo las estrellas.")).to_string(),
            moon => match sky.moon(moon).map(bearing) {
                Some((height, heading)) if height > 0.0 => {
                    let point = point(heading, lang);
                    match lang {
                        Lang::English => format!("Moon {height:.0}° high, in the {point}."),
                        Lang::Spanish => format!("Luna a {height:.0}° de altura, al {point}."),
                    }
                }
                _ => lang.of(("At this time that moon is below the horizon.", "A esa hora esa luna no está en el cielo.")).into(),
            },
        };
    }
    let (rise, set) = (clock(rise), clock(set));
    text + &match lang {
        Lang::English => format!(" Sunrise {rise}, sunset {set}."),
        Lang::Spanish => format!(" Amanece {rise}, anochece {set}."),
    }
}

/// El cielo visto hacia el sur, de este a oeste: por ahí pasan el sol y la luna.
fn preview(ui: &mut Ui, sky: &Sky, lang: Lang) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let painter = ui.painter_at(rect);
    let sun = bearing(sky.sun());
    let day = smoothstep(-10.0, 12.0, sun.0);
    let covered = sky.clouds / 100.0;
    let closed = smoothstep(0.6, 1.0, covered);
    let mix = |a: Color32, b: Color32, t: f32| a.lerp_to_gamma(b, t);
    let grey = mix(Color32::from_rgb(34, 38, 46), Color32::from_rgb(158, 163, 168), day);
    let high = mix(mix(Color32::from_rgb(8, 13, 32), Color32::from_rgb(72, 122, 184), day), grey, closed);
    let glow = (1.0 - (sun.0 / 9.0).abs()).clamp(0.0, 1.0);
    let low =
        mix(mix(Color32::from_rgb(20, 32, 60), Color32::from_rgb(176, 200, 218), day), Color32::from_rgb(238, 146, 78), glow);
    let low = mix(low, grey, closed);
    let mut air = Mesh::default();
    for (corner, color) in
        [(rect.left_top(), high), (rect.right_top(), high), (rect.right_bottom(), low), (rect.left_bottom(), low)]
    {
        air.colored_vertex(corner, color);
    }
    air.add_triangle(0, 1, 2);
    air.add_triangle(0, 2, 3);
    painter.add(air);

    let ground = rect.bottom() - 9.0;
    // De −120° a +120° alrededor del sur: entran la salida y la puesta de cualquier astro.
    let spot = |(height, heading): (f32, f32)| -> Option<Pos2> {
        let across = (heading - 180.0) / 240.0 + 0.5;
        (height > -2.0).then(|| pos2(rect.left() + across * rect.width(), ground - height / TOP * (ground - rect.top())))
    };
    let dark = (1.0 - day).powi(2) * (1.0 - closed);
    let mut dice = 7_u32;
    let mut roll = || {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (dice >> 8) as f32 / (1 << 24) as f32
    };
    for _ in 0..70 {
        let at = pos2(rect.left() + roll() * rect.width(), rect.top() + roll() * (ground - rect.top()));
        painter.circle_filled(at, 0.5 + 0.5 * roll(), Color32::WHITE.gamma_multiply(dark * (0.3 + 0.6 * roll())));
    }
    if let Some(at) = spot(sun) {
        painter.circle_filled(at, 12.0, Color32::from_rgb(255, 226, 150).gamma_multiply(0.25 * (1.0 - closed)));
        painter.circle_filled(
            at,
            6.5,
            mix(Color32::from_rgb(255, 176, 88), Color32::from_rgb(255, 244, 206), 1.0 - glow)
                .gamma_multiply(1.0 - 0.92 * closed),
        );
    }
    if let Some(at) = sky.moon(sky.moon).filter(|_| sky.moon != Moon::New).and_then(|moon| spot(bearing(moon))) {
        draw_moon(&painter, at, sky.moon, (0.45 + 0.55 * (1.0 - day)) * (1.0 - 0.75 * closed));
    }
    // Nubes: grupos de globos. Los primeros aparecen con pocas nubes y los últimos cuando está casi todo cubierto.
    let puff = mix(mix(Color32::from_rgb(40, 48, 66), Color32::from_rgb(242, 245, 248), day), grey, closed * 0.8);
    let puff = mix(puff, Color32::from_rgb(236, 160, 118), glow * 0.6 * (1.0 - closed));
    const GROUPS: usize = 34;
    for i in 0..GROUPS {
        let shown = smoothstep(i as f32, i as f32 + 1.5, covered * (GROUPS as f32 + 1.5));
        // Repartidas a lo ancho sin encimarse: cada una cae en el hueco más grande que dejan las anteriores.
        let across = (0.31 + i as f32 * 0.618_034).fract();
        let at = pos2(rect.left() + across * rect.width(), rect.top() + (0.08 + 0.62 * roll()) * (ground - rect.top()));
        let size = 7.0 + 7.0 * roll();
        for k in 0..5 {
            let lift = size * 0.32 * (1.0 - (k as f32 - 2.0).abs() / 2.4);
            let globe = at + vec2((k as f32 - 2.0) * size * 0.62, -lift);
            painter.circle_filled(globe, size * (0.42 + 0.16 * lift / size), puff.gamma_multiply(0.85 * shown));
        }
    }
    let sand = mix(Color32::from_rgb(30, 29, 32), Color32::from_rgb(178, 146, 98), day);
    painter.rect_filled(Rect::from_min_max(pos2(rect.left(), ground), rect.max), 0.0, mix(sand, grey, 0.35 * closed));
    let ink = mix(Color32::from_gray(170), Color32::from_gray(30), day);
    for (heading, text) in [(90.0, ("E", "E")), (180.0, ("S", "S")), (270.0, ("W", "O"))] {
        if let Some(at) = spot((0.0, heading)) {
            painter.text(at + vec2(0.0, 4.5), Align2::CENTER_CENTER, lang.of(text), FontId::proportional(9.0), ink);
        }
    }
    if sky.moon == Moon::Random && day < 0.5 {
        let text = lang.of(("random moon", "luna al azar"));
        painter.text(rect.right_top() + vec2(-6.0, 5.0), Align2::RIGHT_TOP, text, FontId::proportional(10.0), DIM);
    }
    painter.rect_stroke(rect, 3.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
}

/// La fase, como se ve desde el hemisferio norte: la creciente está iluminada a la derecha.
fn draw_moon(painter: &Painter, at: Pos2, moon: Moon, strength: f32) {
    let (radius, light) = (6.0, Color32::from_rgb(238, 236, 222).gamma_multiply(strength));
    if moon == Moon::Full {
        painter.circle_filled(at, radius, light);
        return;
    }
    let side = if moon == Moon::FirstQuarter { 1.0 } else { -1.0 };
    let half = (0..=14).map(|i| {
        let (sin, cos) = (std::f32::consts::PI * i as f32 / 14.0).sin_cos();
        at + vec2(side * sin, -cos) * radius
    });
    painter.add(Shape::convex_polygon(half.collect(), light, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_reads_what_it_writes() {
        for hour in [0.0, 7.25, 14.75, 23.5] {
            assert_eq!(read_clock(&clock(hour)), Some(hour));
        }
        assert_eq!(
            (read_clock("6,5"), read_clock("21"), read_clock("25:00"), read_clock("ya")),
            (Some(6.5), Some(21.0), None, None)
        );
    }

    #[test]
    fn the_summary_says_what_will_be_seen() {
        let text = |hour: f32, clouds: f32, moon: Moon| summary(&Sky { hour, clouds, moon, ..Default::default() }, Lang::Spanish);
        assert!(text(12.5, 0.0, Moon::Full).starts_with("Día, cielo despejado. Sol a 42° de altura, al sur."));
        assert!(text(20.0, 100.0, Moon::LastQuarter).contains("no está en el cielo"));
        assert!(text(0.5, 30.0, Moon::Full).starts_with("Noche, nubes dispersas. Luna a "));
        assert!(text(6.5, 0.0, Moon::None).starts_with("Amanecer") && text(18.4, 0.0, Moon::None).starts_with("Anochecer"));
    }
}
