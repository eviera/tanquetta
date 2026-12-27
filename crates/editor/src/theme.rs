//! Colores e iconos. Los iconos se dibujan acá, así se ven iguales en cualquier máquina.

use eframe::egui::{
    Color32, Context, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::view::direction;

pub const PANEL: Color32 = Color32::from_rgb(38, 51, 63);
pub const DEEP: Color32 = Color32::from_rgb(24, 33, 41);
pub const LINE: Color32 = Color32::from_rgb(66, 86, 104);
pub const TEXT: Color32 = Color32::from_rgb(214, 224, 232);
pub const DIM: Color32 = Color32::from_rgb(143, 162, 178);
pub const ACCENT: Color32 = Color32::from_rgb(98, 200, 232);
pub const WARNING: Color32 = Color32::from_rgb(245, 190, 80);
pub const OWN: Color32 = Color32::from_rgb(52, 120, 214);
pub const ENEMY: Color32 = Color32::from_rgb(206, 50, 44);
pub const WRECK: Color32 = Color32::from_rgb(70, 66, 62);

pub fn apply(ctx: &Context) {
    ctx.set_theme(eframe::egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL;
        visuals.window_stroke = Stroke::new(1.0, LINE);
        visuals.extreme_bg_color = DEEP;
        visuals.faint_bg_color = Color32::from_rgb(45, 60, 74);
        visuals.override_text_color = Some(TEXT);
        visuals.weak_text_color = Some(DIM);
        visuals.selection.bg_fill = Color32::from_rgb(36, 104, 134);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        visuals.warn_fg_color = WARNING;
        visuals.slider_trailing_fill = true;
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for (state, fill) in [
            (&mut widgets.inactive, Color32::from_rgb(56, 75, 92)),
            (&mut widgets.hovered, Color32::from_rgb(70, 95, 116)),
            (&mut widgets.active, Color32::from_rgb(84, 116, 140)),
            (&mut widgets.open, Color32::from_rgb(56, 75, 92)),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.corner_radius = CornerRadius::same(3);
        }
        style.spacing.item_spacing = vec2(7.0, 6.0);
        style.spacing.button_padding = vec2(8.0, 4.0);
        style.interaction.selectable_labels = false;
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    New,
    Open,
    Save,
    Undo,
    Redo,
    Dice,
    Pointer,
    OwnTank,
    EnemyTank,
    Trash,
    Ruler,
    Circle,
    Fit,
    Play,
}

/// Botón cuadrado de la barra de herramientas.
pub fn icon_button(ui: &mut Ui, icon: Icon, active: bool, enabled: bool, hint: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.0), sense);
    let fill = match (active, enabled && response.hovered()) {
        (true, _) => Color32::from_rgb(36, 104, 134),
        (_, true) => Color32::from_rgb(70, 95, 116),
        _ => Color32::from_rgb(48, 64, 79),
    };
    let border = if active { ACCENT } else { LINE };
    ui.painter().rect(rect.shrink(1.0), 4.0, fill, Stroke::new(1.0, border), StrokeKind::Inside);
    draw(ui.painter(), rect.shrink(8.0), icon, if enabled { TEXT } else { TEXT.gamma_multiply(0.3) }, enabled);
    response.on_hover_text(hint)
}

fn draw(painter: &Painter, rect: Rect, icon: Icon, color: Color32, enabled: bool) {
    let at = |x: f32, y: f32| pos2(rect.min.x + x * rect.width(), rect.min.y + y * rect.height());
    let pen = Stroke::new(1.6, color);
    let line = |points: &[(f32, f32)]| {
        painter.add(Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), pen));
    };
    let shape = |points: &[(f32, f32)]| {
        painter.add(Shape::closed_line(points.iter().map(|&(x, y)| at(x, y)).collect(), pen));
    };
    let solid = |points: &[(f32, f32)]| {
        painter.add(Shape::convex_polygon(points.iter().map(|&(x, y)| at(x, y)).collect(), color, Stroke::NONE));
    };
    let fade = |tint: Color32| if enabled { tint } else { tint.gamma_multiply(0.3) };
    match icon {
        Icon::New => {
            shape(&[(0.15, 0.0), (0.62, 0.0), (0.88, 0.26), (0.88, 1.0), (0.15, 1.0)]);
            line(&[(0.62, 0.0), (0.62, 0.26), (0.88, 0.26)]);
        }
        Icon::Open => {
            line(&[(0.0, 0.88), (0.0, 0.12), (0.36, 0.12), (0.46, 0.26), (0.86, 0.26), (0.86, 0.44)]);
            shape(&[(0.0, 0.88), (0.18, 0.44), (1.02, 0.44), (0.84, 0.88)]);
        }
        Icon::Save => {
            shape(&[(0.04, 0.04), (0.78, 0.04), (0.96, 0.22), (0.96, 0.96), (0.04, 0.96)]);
            line(&[(0.28, 0.06), (0.28, 0.34), (0.70, 0.34), (0.70, 0.06)]);
            line(&[(0.24, 0.94), (0.24, 0.58), (0.76, 0.58), (0.76, 0.94)]);
        }
        Icon::Undo | Icon::Redo => {
            let flip = |x: f32| if icon == Icon::Undo { x } else { 1.0 - x };
            let curve: Vec<_> = (0..=14)
                .map(|i| {
                    let angle = -1.25 + 3.3 * i as f32 / 14.0;
                    (flip(0.48 + 0.42 * angle.sin()), 0.60 - 0.36 * angle.cos())
                })
                .collect();
            line(&curve);
            solid(&[(flip(-0.02), 0.50), (flip(0.08), 0.12), (flip(0.38), 0.42)]);
        }
        Icon::Dice => {
            painter.rect_stroke(Rect::from_min_max(at(0.02, 0.02), at(0.98, 0.98)), 4.0, pen, StrokeKind::Middle);
            for (x, y) in [(0.28, 0.28), (0.72, 0.28), (0.5, 0.5), (0.28, 0.72), (0.72, 0.72)] {
                painter.circle_filled(at(x, y), 0.09 * rect.width(), color);
            }
        }
        Icon::Pointer => {
            solid(&[(0.18, 0.0), (0.18, 0.80), (0.38, 0.62)]);
            solid(&[(0.18, 0.0), (0.38, 0.62), (0.78, 0.56)]);
            solid(&[(0.34, 0.58), (0.50, 0.54), (0.68, 0.94), (0.53, 1.0)]);
        }
        Icon::OwnTank | Icon::EnemyTank => {
            let tint =
                fade(if icon == Icon::OwnTank { Color32::from_rgb(104, 168, 250) } else { Color32::from_rgb(244, 104, 92) });
            tank(painter, rect.center() + vec2(-0.5, 1.5), 45.0, 45.0, 1.12 * rect.width(), 0.6 * rect.width(), tint, DEEP);
        }
        Icon::Trash => {
            line(&[(0.04, 0.20), (0.96, 0.20)]);
            line(&[(0.34, 0.18), (0.34, 0.03), (0.66, 0.03), (0.66, 0.18)]);
            shape(&[(0.14, 0.20), (0.22, 1.0), (0.78, 1.0), (0.86, 0.20)]);
            line(&[(0.40, 0.40), (0.42, 0.80)]);
            line(&[(0.60, 0.40), (0.58, 0.80)]);
        }
        Icon::Ruler => {
            line(&[(0.0, 0.18), (0.0, 0.82)]);
            line(&[(1.0, 0.18), (1.0, 0.82)]);
            line(&[(0.0, 0.5), (1.0, 0.5)]);
            solid(&[(0.02, 0.5), (0.24, 0.34), (0.24, 0.66)]);
            solid(&[(0.98, 0.5), (0.76, 0.34), (0.76, 0.66)]);
        }
        Icon::Circle => {
            painter.circle_stroke(at(0.5, 0.5), 0.5 * rect.width(), pen);
            painter.circle_filled(at(0.5, 0.5), 1.8, color);
            line(&[(0.5, 0.5), (0.86, 0.16)]);
        }
        Icon::Fit => {
            for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                let inner = |v: f32| if v == 0.0 { 0.3 } else { 0.7 };
                line(&[(inner(x), y), (x, y), (x, inner(y))]);
            }
            painter.rect_filled(Rect::from_min_max(at(0.32, 0.32), at(0.68, 0.68)), 1.0, color);
        }
        Icon::Play => solid(&[(0.18, 0.02), (0.96, 0.5), (0.18, 0.98)]),
    }
}

/// Un tanque visto de arriba: casco, orugas, torreta y cañón. `turret` es el rumbo de la torreta, no su giro.
#[expect(clippy::too_many_arguments, reason = "todo hace falta para dibujarlo")]
pub fn tank(painter: &Painter, center: Pos2, heading: f32, turret: f32, length: f32, width: f32, fill: Color32, ink: Color32) {
    let (ahead, aim) = (direction(heading), direction(turret));
    let side = vec2(-ahead.y, ahead.x);
    let at = |along: f32, across: f32| center + ahead * along * length / 2.0 + side * across * width / 2.0;
    let pen = Stroke::new((length / 26.0).clamp(1.0, 2.0), ink);
    let quad = |points: [(f32, f32); 4], fill: Color32| {
        painter.add(Shape::convex_polygon(points.map(|(along, across)| at(along, across)).to_vec(), fill, pen));
    };
    let dark = fill.lerp_to_gamma(Color32::BLACK, 0.38);
    for flank in [-1.0, 1.0] {
        quad([(1.0, flank), (1.0, 0.56 * flank), (-1.0, 0.56 * flank), (-1.0, flank)], dark);
    }
    painter.add(Shape::convex_polygon(
        [(0.94, -0.45), (0.94, 0.45), (0.70, 0.62), (-0.94, 0.62), (-0.94, -0.62), (0.70, -0.62)]
            .map(|(along, across)| at(along, across))
            .to_vec(),
        fill,
        pen,
    ));
    let muzzle = center + aim * 0.66 * length;
    painter.line_segment([center, muzzle], Stroke::new((0.17 * width).max(2.6), ink));
    painter.line_segment([center, muzzle], Stroke::new((0.08 * width).max(1.2), fill.lerp_to_gamma(Color32::WHITE, 0.45)));
    painter.circle(center, 0.34 * width, fill.lerp_to_gamma(Color32::WHITE, 0.22), pen);
}
