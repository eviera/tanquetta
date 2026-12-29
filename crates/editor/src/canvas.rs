//! El mapa: fondo, cuadrícula, tanques y mediciones, y todo lo que se hace sobre él con el mouse o el pad.

use std::{sync::Arc, time::Duration};

use common::Lang;
use eframe::egui::{
    Align2, Color32, CursorGrab, CursorIcon, Event, FontId, Key, MouseWheelUnit, Painter, PointerButton, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, TextureOptions, Ui, Vec2, ViewportCommand, pos2, vec2,
};
use map::{Growth, KINDS, SIZE, Town, Unit, Who};

use crate::{
    editor::{Card, Editor, Measure, Tool, map_point, patrol_radius},
    relief::{self, Field, Style},
    theme::{self, ACCENT, DEEP, ENEMY, OWN, WRECK},
    view::{RULER, SQUARE, View, bearing, column, direction},
};

/// Largo mínimo con el que se dibuja un tanque, en puntos. De cerca se ve a escala.
const SMALLEST: f32 = 24.0;
/// Cuánto acerca subir los tres dedos el alto entero del pad (exponente: 2,2 es unas 9 veces).
const SWIPE: f32 = 2.2;
/// Hasta dónde se toma algo con el puntero, en puntos.
const REACH: f32 = 11.0;

/// Lo que se está haciendo con el botón apretado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    None,
    /// Corre el mapa. Si se suelta sin haberlo movido, era un clic.
    Pan {
        from: Pos2,
    },
    Move {
        who: Who,
        /// Del puntero al centro del tanque, en metros.
        grip: Vec2,
        from: Pos2,
        moved: bool,
    },
    Turn(Who),
    /// Lo mismo con el pueblo entero.
    MoveTown {
        grip: Vec2,
        from: Pos2,
        moved: bool,
    },
    TurnTown,
    /// Recién puesto: mientras no se suelte, se orienta hacia el puntero.
    Place {
        who: Who,
        from: Pos2,
    },
    /// Estira una medición. `loose` es cuando se hizo clic sin arrastrar: sigue al puntero hasta el clic siguiente.
    Stretch {
        index: usize,
        from: Pos2,
        loose: bool,
    },
}

/// Con qué se pintó el fondo que está a la vista.
#[derive(Clone)]
pub struct Painted {
    view: View,
    style: Style,
    field: Arc<Field>,
    fine: bool,
    world: Rect,
}

pub fn show(editor: &mut Editor, ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let before = editor.view;
    editor.view.rect = rect;
    if editor.view.whole && before.rect != rect {
        editor.view.fit();
    }
    navigate(editor, ui, &response);
    swipe(editor, ui, &response);
    handle_pointer(editor, ui, &response);

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, DEEP);
    background(editor, ui, &painter, before != editor.view);
    if editor.show_plants {
        sprouts(editor, &painter);
    }
    if editor.show_grid {
        grid(editor, &painter);
    }
    town(editor, &painter);
    units(editor, &painter);
    measures(editor, &painter);
    frame(editor, &painter);
}

fn navigate(editor: &mut Editor, ui: &Ui, response: &Response) {
    let Some(pointer) = ui.input(|input| input.pointer.hover_pos()).filter(|_| response.contains_pointer()) else { return };
    let fingers_zoom = editor.fingers_zoom;
    let (mut factor, mut shift) = ui.input(|input| {
        let (mut factor, mut shift) = (input.zoom_delta(), Vec2::ZERO);
        for event in &input.events {
            let Event::MouseWheel { unit, delta, modifiers, .. } = event else { continue };
            // Con Comando ya cuenta como acercar: viene en `zoom_delta`.
            if modifiers.command || modifiers.ctrl {
                continue;
            }
            match unit {
                // Una rueda de mouse avanza de a renglones; el pad, de a puntos.
                MouseWheelUnit::Point if !fingers_zoom => shift += *delta,
                MouseWheelUnit::Point => factor *= (delta.y * 0.006).exp(),
                _ => factor *= 1.18f32.powf(delta.y.clamp(-4.0, 4.0)),
            }
        }
        (factor, shift)
    });
    if !ui.ctx().egui_wants_keyboard_input() {
        ui.input(|input| {
            let held = |key| input.key_down(key) as i32 as f32;
            let step = 900.0 * input.stable_dt.min(0.05);
            shift += step * vec2(held(Key::ArrowLeft) - held(Key::ArrowRight), held(Key::ArrowUp) - held(Key::ArrowDown));
            factor *= (1.8 * input.stable_dt.min(0.05) * (held(Key::Plus).max(held(Key::Equals)) - held(Key::Minus))).exp();
        });
    }
    if shift != Vec2::ZERO || factor != 1.0 {
        // Fuera de `input`: adentro, pedir otro cuadro deja todo trabado.
        ui.ctx().request_repaint();
    }
    if shift != Vec2::ZERO {
        editor.view.pan(shift);
    }
    if factor != 1.0 {
        editor.view.zoom(factor, pointer);
    }
}

/// Tres dedos sobre el pad: hacia arriba acerca y hacia abajo aleja, con cualquier herramienta y también sobre un tanque.
///
/// Con «arrastrar con tres dedos» activado, macOS manda a la vez un arrastre de mouse: se ignora mientras dure el gesto,
/// y la flecha se deja quieta, como al correr el mapa con dos dedos.
fn swipe(editor: &mut Editor, ui: &Ui, response: &Response) {
    let (climb, three) = (editor.trackpad.take(), editor.trackpad.three());
    let (pointer, down) = ui.input(|input| (input.pointer.interact_pos(), input.pointer.primary_down()));
    if editor.swipe.is_none() && three {
        let free = matches!(editor.gesture, Gesture::None | Gesture::Stretch { loose: true, .. });
        editor.swipe = pointer.filter(|_| response.contains_pointer() && free);
    } else if !three && !down {
        editor.swipe = None;
    }
    if let Some(around) = editor.swipe
        && climb != 0.0
    {
        editor.view.zoom((SWIPE * climb).exp(), around);
    }
    let freeze = editor.swipe.is_some() && editor.trackpad.resting();
    if freeze != editor.frozen {
        editor.frozen = freeze;
        let grab = if freeze { CursorGrab::Locked } else { CursorGrab::None };
        ui.ctx().send_viewport_cmd(ViewportCommand::CursorGrab(grab));
    }
    if editor.swipe.is_some() {
        // Para enterarse de que terminó aunque no llegue ningún otro aviso.
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// Largo y ancho con los que se dibuja un tanque, en puntos.
fn drawn_size(unit: &Unit, scale: f32) -> (f32, f32) {
    let (length, width) = unit.model.sheet().size;
    let long = (length * scale).max(SMALLEST);
    (long, long * width / length)
}

/// Lugar de la manija para girar el tanque elegido.
pub fn handle(unit: &Unit, view: View) -> Pos2 {
    view.to_screen(unit.at.into()) + direction(unit.heading) * (0.5 * drawn_size(unit, view.scale).0 + 24.0)
}

fn unit_at(editor: &Editor, pointer: Pos2) -> Option<Who> {
    let reach = |unit: &Unit| (0.5 * drawn_size(unit, editor.view.scale).0).max(REACH);
    let near = editor.map.units().map(|(who, unit)| (who, editor.view.to_screen(unit.at.into()).distance(pointer), reach(unit)));
    near.filter(|(_, distance, reach)| distance <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(who, ..)| who)
}

/// Las manijas del pueblo: la del centro lo mueve y la otra lo gira.
pub fn town_handles(town: &Town, view: View) -> [Pos2; 2] {
    let center = view.to_screen(town.at.into());
    [center, center + direction(town.turn) * (town.half().y * view.scale + 26.0)]
}

/// Qué manija del pueblo está bajo el puntero.
fn town_grip(editor: &Editor, pointer: Pos2) -> Option<usize> {
    let handles = town_handles(editor.map.land.town.as_ref()?, editor.view);
    handles.iter().position(|handle| handle.distance(pointer) < REACH + 2.0)
}

/// Medición bajo el puntero: su lugar y qué parte es.
fn measure_at(editor: &Editor, pointer: Pos2) -> Option<(usize, bool)> {
    let view = editor.view;
    editor.measures.iter().enumerate().rev().find_map(|(i, measure)| {
        let (from, to) = (view.to_screen(measure.from), view.to_screen(measure.to));
        if to.distance(pointer) < REACH {
            return Some((i, true));
        }
        let along = to - from;
        let t = ((pointer - from).dot(along) / along.length_sq().max(1.0)).clamp(0.0, 1.0);
        let on_line = (from + along * t).distance(pointer) < 7.0;
        let on_ring = measure.round && (from.distance(pointer) - along.length()).abs() < 7.0;
        (on_line || on_ring).then_some((i, false))
    })
}

/// Si el puntero está casi sobre un tanque, mide justo desde su centro.
fn snapped(editor: &Editor, pointer: Pos2) -> Vec2 {
    match unit_at(editor, pointer).and_then(|who| editor.map.unit(who)) {
        Some(unit) => unit.at.into(),
        None => editor.view.to_world(pointer).clamp(Vec2::splat(-SIZE / 2.0), Vec2::splat(SIZE / 2.0)),
    }
}

fn handle_pointer(editor: &mut Editor, ui: &Ui, response: &Response) {
    let (pointer, pressed, middle, down, space) = ui.input(|input| {
        let pointer = &input.pointer;
        (
            pointer.interact_pos(),
            pointer.button_pressed(PointerButton::Primary),
            pointer.button_pressed(PointerButton::Middle),
            pointer.primary_down() || pointer.middle_down(),
            input.key_down(Key::Space),
        )
    });
    let over = response.contains_pointer();
    editor.hover = pointer.filter(|_| over).map(|pointer| editor.view.to_world(pointer)).filter(|at| {
        // Afuera del mapa no hay nada que contar.
        at.abs().max_elem() <= SIZE / 2.0
    });
    let Some(pointer) = pointer else { return };
    let world = editor.view.to_world(pointer);

    if editor.swipe.is_some() && pressed {
        // Es el arrastre que acompaña a los tres dedos: no es un clic.
    } else if over && (pressed || middle) {
        editor.card = None;
        ui.memory_mut(|memory| {
            if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
        if let Gesture::Stretch { index, loose: true, .. } = editor.gesture {
            // El segundo clic termina la medición.
            finish_measure(editor, index);
        } else if middle || space {
            editor.gesture = Gesture::Pan { from: pointer };
        } else {
            begin(editor, pointer, world);
        }
    } else {
        follow(editor, ui, pointer, world, down);
    }

    if over && response.secondary_clicked() {
        editor.gesture = Gesture::None;
        let card = match (unit_at(editor, pointer), measure_at(editor, pointer)) {
            (Some(who), _) => Card::Unit(who),
            (None, Some((index, _))) => Card::Measure(index),
            _ => Card::Spot(world),
        };
        editor.open_card(card, pointer);
    }

    let icon = match (editor.gesture, editor.tool) {
        (Gesture::Pan { .. } | Gesture::Move { .. } | Gesture::Turn(_) | Gesture::MoveTown { .. } | Gesture::TurnTown, _) => {
            CursorIcon::Grabbing
        }
        (_, Tool::Select) if over && (unit_at(editor, pointer).is_some() || town_grip(editor, pointer).is_some()) => {
            CursorIcon::Grab
        }
        (_, Tool::Select) => CursorIcon::Default,
        _ => CursorIcon::Crosshair,
    };
    if over {
        ui.ctx().set_cursor_icon(icon);
    }
}

/// Se apretó el botón sobre el mapa.
fn begin(editor: &mut Editor, pointer: Pos2, world: Vec2) {
    editor.gesture = match editor.tool {
        Tool::Select => {
            let chosen = editor.selected.and_then(|who| Some((who, editor.map.unit(who)?)));
            let on_handle = chosen.filter(|(_, unit)| handle(unit, editor.view).distance(pointer) < REACH);
            if let Some((who, _)) = on_handle {
                Gesture::Turn(who)
            } else if let Some(who) = unit_at(editor, pointer) {
                let center = editor.map.unit(who).map_or(world, |unit| unit.at.into());
                editor.selected = Some(who);
                Gesture::Move { who, grip: center - world, from: pointer, moved: false }
            } else if let Some((index, true)) = measure_at(editor, pointer) {
                Gesture::Stretch { index, from: pointer, loose: false }
            } else if let (Some(handle), Some(town)) = (town_grip(editor, pointer), &editor.map.land.town) {
                match handle {
                    0 => Gesture::MoveTown { grip: Vec2::from(town.at) - world, from: pointer, moved: false },
                    _ => Gesture::TurnTown,
                }
            } else {
                Gesture::Pan { from: pointer }
            }
        }
        Tool::Player | Tool::Enemy => {
            let who = if editor.tool == Tool::Player { editor.bring(world) } else { editor.add(editor.enemy, world) };
            editor.selected = Some(who);
            Gesture::Place { who, from: pointer }
        }
        Tool::Ruler | Tool::Circle => {
            let from = snapped(editor, pointer);
            editor.measures.push(Measure { from, to: from, round: editor.tool == Tool::Circle });
            Gesture::Stretch { index: editor.measures.len() - 1, from: pointer, loose: false }
        }
    };
}

/// Se mueve el puntero, o se soltó el botón.
fn follow(editor: &mut Editor, ui: &Ui, pointer: Pos2, world: Vec2, down: bool) {
    match &mut editor.gesture {
        Gesture::None => {}
        Gesture::Pan { from } => {
            if down {
                editor.view.pan(ui.input(|input| input.pointer.delta()));
            } else {
                if from.distance(pointer) < 4.0 {
                    editor.selected = None;
                }
                editor.gesture = Gesture::None;
            }
        }
        Gesture::Move { who, grip, from, moved } => {
            // Un clic con la mano temblorosa no lo corre de lugar.
            *moved |= from.distance(pointer) > 4.0;
            let (who, place, go) = (*who, world + *grip, *moved);
            if let (true, Some(unit)) = (go, editor.map.unit_mut(who)) {
                unit.at = map_point(place);
            }
            if !down {
                editor.gesture = Gesture::None;
            }
        }
        Gesture::Turn(who) => {
            let who = *who;
            if let Some(unit) = editor.map.unit_mut(who) {
                unit.heading = bearing(unit.at.into(), world).round().rem_euclid(360.0);
            }
            if !down {
                editor.gesture = Gesture::None;
            }
        }
        Gesture::MoveTown { grip, from, moved } => {
            *moved |= from.distance(pointer) > 4.0;
            let (place, go) = (world + *grip, *moved);
            if let (true, Some(town)) = (go, &mut editor.map.land.town) {
                town.at = (place.x.round(), place.y.round());
                town.tidy();
            }
            if !down {
                editor.gesture = Gesture::None;
            }
        }
        Gesture::TurnTown => {
            if let Some(town) = &mut editor.map.land.town {
                town.turn = bearing(town.at.into(), world).round().rem_euclid(360.0);
            }
            if !down {
                editor.gesture = Gesture::None;
            }
        }
        Gesture::Place { who, from } => {
            let (who, from) = (*who, *from);
            if from.distance(pointer) > 14.0
                && let Some(unit) = editor.map.unit_mut(who)
            {
                unit.heading = bearing(unit.at.into(), world).round().rem_euclid(360.0);
            }
            if !down {
                editor.gesture = Gesture::None;
                // El propio es uno solo: una vez puesto, se vuelve a la herramienta de siempre.
                if editor.tool == Tool::Player {
                    editor.tool = Tool::Select;
                }
            }
        }
        Gesture::Stretch { index, from, loose } => {
            let (index, short, waiting) = (*index, from.distance(pointer) < 5.0, *loose);
            if !down && !waiting {
                if short {
                    *loose = true;
                } else {
                    finish_measure(editor, index);
                }
                return;
            }
            let to = snapped(editor, pointer);
            if let Some(measure) = editor.measures.get_mut(index) {
                measure.to = to;
            }
        }
    }
}

fn finish_measure(editor: &mut Editor, index: usize) {
    editor.gesture = Gesture::None;
    if editor.measures.get(index).is_some_and(|measure| measure.from.distance(measure.to) < 0.5) {
        editor.measures.remove(index);
    }
}

trait Distance {
    fn distance(self, other: Self) -> f32;
}
impl Distance for Vec2 {
    fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }
}

/// Pinta el relieve de nuevo solo si cambió algo. Mientras se mueve, a media resolución.
fn background(editor: &mut Editor, ui: &Ui, painter: &Painter, moving: bool) {
    let (view, field) = (editor.view, editor.field.clone());
    let fresh = editor.painted.as_ref().is_some_and(|painted| {
        painted.view == view && painted.style == editor.style && Arc::ptr_eq(&painted.field, &field) && (painted.fine || moving)
    });
    if !fresh {
        let world = view.world_rect();
        if world.is_positive() {
            let detail = ui.ctx().pixels_per_point() * if moving { 0.5 } else { 1.0 };
            let most = ui.input(|input| input.max_texture_side);
            let side = |metres: f32| ((metres * view.scale * detail).ceil() as usize).clamp(1, most);
            let size = [side(world.width()), side(world.height())];
            let image = relief::paint(&field, editor.style, world, size, view.scale);
            match &mut editor.texture {
                Some(texture) => texture.set(image, TextureOptions::LINEAR),
                None => editor.texture = Some(ui.ctx().load_texture("relieve", image, TextureOptions::LINEAR)),
            }
        }
        editor.painted = Some(Painted { view, style: editor.style, field, fine: !moving, world });
        if moving {
            ui.ctx().request_repaint();
        }
    }
    if let (Some(texture), Some(painted)) = (&editor.texture, &editor.painted)
        && painted.world.is_positive()
    {
        let place = Rect::from_min_max(view.to_screen(painted.world.min.to_vec2()), view.to_screen(painted.world.max.to_vec2()));
        painter.image(texture.id(), place, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

/// Rocas y plantas. De lejos, solo las grandes.
fn sprouts(editor: &Editor, painter: &Painter) {
    let view = editor.view;
    let world = view.world_rect().expand(3.0);
    let clearings = editor.map.clearings();
    for sprout in &editor.field.sprouts {
        let kind = &KINDS[sprout.kind];
        let (radius, color, from) = match (kind.growth, kind.name) {
            (Growth::Cactus, _) => (1.0, Color32::from_rgb(72, 104, 52), 0.0),
            (Growth::Shrub, _) => (0.7, Color32::from_rgb(122, 124, 70), 1.4),
            (Growth::Tree, _) => (3.0, Color32::from_rgb(58, 84, 42), 0.35),
            (Growth::Hedge, _) => (1.1, Color32::from_rgb(66, 88, 44), 0.7),
            (_, "rock") => (0.5, Color32::from_rgb(112, 92, 74), 1.4),
            _ => (1.5, Color32::from_rgb(104, 82, 64), 0.0),
        };
        if view.scale < from || !world.contains(pos2(sprout.at.x, sprout.at.y)) {
            continue;
        }
        if clearings.iter().any(|(center, reach)| center.distance(sprout.at) < *reach) {
            continue;
        }
        let at = view.to_screen(vec2(sprout.at.x, sprout.at.y));
        let radius = radius * sprout.size * view.scale;
        if radius < 2.5 {
            painter.rect_filled(Rect::from_center_size(at, Vec2::splat((2.0 * radius).max(1.4))), 0.0, color);
        } else {
            painter.circle(at, radius, color, Stroke::new(1.0, color.lerp_to_gamma(Color32::BLACK, 0.4)));
        }
    }
}

fn grid(editor: &Editor, painter: &Painter) {
    let view = editor.view;
    let area = view.map_rect();
    let line = |v: f32, vertical: bool, stroke: Stroke| {
        let at = view.to_screen(Vec2::splat(v));
        let points = if vertical {
            [pos2(at.x, area.top()), pos2(at.x, area.bottom())]
        } else {
            [pos2(area.left(), at.y), pos2(area.right(), at.y)]
        };
        painter.line_segment(points, stroke);
    };
    let ink = |alpha: u8| Color32::from_rgba_unmultiplied(20, 26, 34, alpha);
    // De cerca se agregan líneas cada 10 metros.
    if view.scale > 5.0 {
        for i in 0..=(SIZE / 10.0) as i32 {
            for vertical in [true, false] {
                line(i as f32 * 10.0 - SIZE / 2.0, vertical, Stroke::new(1.0, ink(34)));
            }
        }
    }
    let squares = (SIZE / SQUARE) as i32;
    for i in 0..=squares {
        let main = i % 5 == 0;
        let stroke = Stroke::new(if main { 1.4 } else { 1.0 }, ink(if main { 170 } else { 84 }));
        for vertical in [true, false] {
            line(i as f32 * SQUARE - SIZE / 2.0, vertical, stroke);
        }
    }
    // El nombre de cada cuadro, cuando entra.
    let side = SQUARE * view.scale;
    if side > 84.0 {
        for col in 0..squares {
            for row in 0..squares {
                let corner = view.to_screen(vec2(col as f32, row as f32) * SQUARE - Vec2::splat(SIZE / 2.0));
                if view.rect.intersects(Rect::from_min_size(corner, Vec2::splat(side))) {
                    let name = format!("{}{}", column(col), row + 1);
                    painter.text(corner + vec2(5.0, 3.0), Align2::LEFT_TOP, name, FontId::proportional(13.0), ink(170));
                }
            }
        }
    }
}

/// Reglas con letras y números, escala gráfica y norte.
fn frame(editor: &Editor, painter: &Painter) {
    let (view, rect) = (editor.view, editor.view.rect);
    let font = FontId::proportional(11.5);
    if editor.show_grid {
        let band = Color32::from_rgba_unmultiplied(24, 33, 41, 215);
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), RULER));
        let left = Rect::from_min_size(rect.min, vec2(RULER, rect.height()));
        painter.rect_filled(top, 0.0, band);
        painter.rect_filled(left, 0.0, band);
        let side = SQUARE * view.scale;
        let every = if side < 17.0 { 2 } else { 1 };
        let mark = editor.hover.map(|at| ((at + Vec2::splat(SIZE / 2.0)) / SQUARE).floor());
        for i in (0..(SIZE / SQUARE) as i32).step_by(every) {
            let middle = view.to_screen(Vec2::splat((i as f32 + 0.5) * SQUARE - SIZE / 2.0));
            let color = |here: Option<f32>| if here == Some(i as f32) { ACCENT } else { theme::DIM };
            if middle.x > rect.left() + RULER {
                let at = pos2(middle.x, top.center().y);
                painter.text(at, Align2::CENTER_CENTER, column(i), font.clone(), color(mark.map(|m| m.x)));
            }
            if middle.y > rect.top() + RULER {
                let at = pos2(left.center().x, middle.y);
                painter.text(at, Align2::CENTER_CENTER, i + 1, font.clone(), color(mark.map(|m| m.y)));
            }
        }
    }

    let length = [5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0f32]
        .into_iter()
        .rfind(|metres| metres * view.scale < 170.0)
        .unwrap_or(5.0);
    let corner = pos2(rect.left() + 34.0, rect.bottom() - 18.0);
    let end = corner + vec2(length * view.scale, 0.0);
    let plate = Rect::from_min_max(corner - vec2(9.0, 24.0), end + vec2(9.0, 8.0));
    painter.rect_filled(plate, 3.0, Color32::from_rgba_unmultiplied(24, 33, 41, 190));
    let pen = Stroke::new(1.5, theme::TEXT);
    painter.line(vec![corner - vec2(0.0, 6.0), corner, end, end - vec2(0.0, 6.0)], pen);
    let middle = corner + (end - corner) / 2.0 - vec2(0.0, 4.0);
    painter.text(middle, Align2::CENTER_BOTTOM, format!("{length} m"), font, theme::TEXT);

    let north = pos2(rect.right() - 28.0, rect.top() + RULER + 34.0);
    painter.circle_filled(north, 19.0, Color32::from_rgba_unmultiplied(24, 33, 41, 190));
    let needle = [vec2(0.0, -14.0), vec2(5.0, 3.0), vec2(0.0, 0.0), vec2(-5.0, 3.0)].map(|v| north + v);
    painter.add(Shape::convex_polygon(vec![needle[0], needle[1], needle[2]], ACCENT, Stroke::NONE));
    painter.add(Shape::convex_polygon(vec![needle[0], needle[2], needle[3]], theme::TEXT, Stroke::NONE));
    painter.text(north + vec2(0.0, 9.0), Align2::CENTER_CENTER, "N", FontId::proportional(11.0), theme::TEXT);
}

/// El contorno del pueblo y sus manijas. Mientras se lo arrastra, las casas llegan un momento después.
fn town(editor: &Editor, painter: &Painter) {
    let (view, Some(town)) = (editor.view, &editor.map.land.town) else { return };
    let (ahead, half) = (direction(town.turn), town.half());
    let (side, center) = (vec2(-ahead.y, ahead.x), Vec2::from(town.at));
    let corner = |x: f32, y: f32| view.to_screen(center + side * (x * half.x) + ahead * (y * half.y));
    let edge = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0), corner(-1.0, -1.0)];
    let busy = matches!(editor.gesture, Gesture::MoveTown { .. } | Gesture::TurnTown);
    let ink = if busy { ACCENT } else { ACCENT.gamma_multiply(0.75) };
    painter.extend(Shape::dashed_line(&edge, Stroke::new(1.6, ink), 7.0, 5.0));
    let [grip, turn] = town_handles(town, view);
    painter.line_segment([corner(0.0, 1.0), turn], Stroke::new(1.6, ink));
    painter.circle(turn, 5.5, ACCENT, Stroke::new(1.5, DEEP));
    // Una casita, para que se sepa qué mueve.
    painter.circle(grip, 12.0, ACCENT, Stroke::new(1.5, DEEP));
    let roof = [vec2(0.0, -7.5), vec2(7.0, -1.0), vec2(-7.0, -1.0)].map(|point| grip + point);
    painter.add(Shape::convex_polygon(roof.to_vec(), DEEP, Stroke::NONE));
    painter.rect_filled(Rect::from_min_max(grip + vec2(-4.5, -1.0), grip + vec2(4.5, 6.0)), 0.0, DEEP);
}

fn units(editor: &Editor, painter: &Painter) {
    let view = editor.view;
    let mut tags = Vec::new();
    // Primero las zonas, así ningún tanque queda tapado.
    for (who, unit) in editor.map.units() {
        let Some(radius) = patrol_radius(unit) else { continue };
        let center = view.to_screen(unit.at.into());
        let color = ENEMY.gamma_multiply(if editor.selected == Some(who) { 1.0 } else { 0.7 });
        painter.circle_filled(center, radius * view.scale, ENEMY.gamma_multiply(0.10));
        ring(painter, center, radius * view.scale, Stroke::new(1.4, color));
    }
    // Hasta dónde ve el elegido.
    if let Some((Who::Enemy(_), unit)) = editor.selected.and_then(|who| Some((who, editor.map.unit(who)?)))
        && !unit.wrecked()
        && unit.shells() > 0
        && let Some(crew) = unit.skill.crew()
    {
        let metres = crew.spots(editor.map.player.model);
        let (center, radius) = (view.to_screen(unit.at.into()), metres * view.scale);
        // El borde oscuro la despega del terreno, que es casi tan claro como la línea.
        painter.circle_filled(center, radius, ACCENT.gamma_multiply(0.10));
        painter.add(Shape::line(circle(center, radius), Stroke::new(5.5, Color32::from_black_alpha(150))));
        ring(painter, center, radius, Stroke::new(2.6, ACCENT));
        if let Some(at) = label_place(center, radius, view.rect) {
            let metres = (metres / 10.0).round() * 10.0;
            let text =
                editor.lang.of((format!("spots you when still: {metres:.0} m"), format!("te descubre quieto: {metres:.0} m")));
            tag(painter, at, Align2::CENTER_CENTER, &text, ACCENT);
        }
    }
    for (who, unit) in editor.map.units() {
        let at = view.to_screen(unit.at.into());
        if !view.rect.expand(60.0).contains(at) {
            continue;
        }
        let (length, width) = drawn_size(unit, view.scale);
        let fill = match who {
            _ if unit.wrecked() => WRECK,
            Who::Player => OWN,
            Who::Enemy(_) => ENEMY,
        };
        if editor.selected == Some(who) {
            painter.circle(at, 0.62 * length + 4.0, ACCENT.gamma_multiply(0.18), Stroke::new(2.0, ACCENT));
            let grip = handle(unit, view);
            painter.line_segment([at + direction(unit.heading) * (0.62 * length + 4.0), grip], Stroke::new(1.6, ACCENT));
            painter.circle(grip, 5.5, ACCENT, Stroke::new(1.5, DEEP));
        }
        let ink = Color32::from_rgb(16, 20, 26);
        theme::tank(painter, at, unit.heading, unit.heading + unit.turret, length, width, fill, ink);

        // Si la manija apunta hacia abajo, el nombre va más allá, así no la tapa.
        let below_handle = editor.selected == Some(who) && direction(unit.heading).y > 0.5;
        let below = at + vec2(0.0, if below_handle { 0.5 * length + 34.0 } else { 0.62 * length + 5.0 });
        let damaged = unit.damage > 0.0 && !unit.wrecked();
        if damaged {
            let bar = Rect::from_center_size(below + vec2(0.0, 1.0), vec2(30.0, 4.0));
            let left = 1.0 - unit.damage / 100.0;
            painter.rect_filled(bar.expand(1.0), 1.0, ink);
            let color = eframe::egui::ecolor::Hsva::new(left / 3.0, 0.85, 0.88, 1.0);
            painter.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * left, bar.height())), 0.0, color);
        }
        let mut name = editor.name_of(who);
        if unit.wrecked() {
            name += editor.lang.of((" (wreck)", " (carcasa)"));
        } else if who != Who::Player && !unit.objective {
            name += " (extra)";
        }
        tags.push((who, below + vec2(0.0, if damaged { 6.0 } else { 0.0 }), name));
    }
    // De lejos los nombres se amontonan: van primero el elegido y el propio, y los que no entran no se escriben.
    tags.sort_by_key(|(who, ..)| (editor.selected != Some(*who), *who != Who::Player));
    let mut taken: Vec<Rect> = Vec::new();
    for (_, at, name) in tags {
        let place = Align2::CENTER_TOP.anchor_size(at, vec2(6.4 * name.chars().count() as f32 + 8.0, 16.0));
        if taken.iter().all(|other| !other.intersects(place)) {
            tag(painter, at, Align2::CENTER_TOP, &name, theme::TEXT);
            taken.push(place);
        }
    }
}

/// Puntos de una circunferencia.
fn circle(center: Pos2, radius: f32) -> Vec<Pos2> {
    let steps = (radius * 0.5).clamp(40.0, 220.0) as i32;
    let point = |i: i32| center + Vec2::angled(i as f32 / steps as f32 * std::f32::consts::TAU) * radius;
    (0..=steps).map(point).collect()
}

/// Circunferencia de rayas.
fn ring(painter: &Painter, center: Pos2, radius: f32, stroke: Stroke) {
    painter.extend(Shape::dashed_line(&circle(center, radius), stroke, 7.0, 5.0));
}

/// Dónde escribir el cartel de una circunferencia: arriba, o en el punto más cercano a ese que se vea entero.
pub fn label_place(center: Pos2, radius: f32, visible: Rect) -> Option<Pos2> {
    let room = Rect::from_min_max(visible.min + vec2(RULER + 100.0, RULER + 14.0), visible.max - vec2(100.0, 14.0));
    (0..=720)
        .map(|quarter| quarter as f32 / 4.0)
        .flat_map(|degrees| [degrees, -degrees])
        .map(|degrees| center + direction(degrees) * radius)
        .find(|at| room.contains(*at))
}

/// Texto con fondo, para que se lea sobre cualquier terreno.
fn tag(painter: &Painter, at: Pos2, align: Align2, text: &str, color: Color32) {
    let galley = painter.layout_no_wrap(text.into(), FontId::proportional(12.0), color);
    let place = align.anchor_size(at, galley.size());
    painter.rect_filled(place.expand2(vec2(4.0, 1.0)), 3.0, Color32::from_rgba_unmultiplied(18, 25, 32, 205));
    painter.galley(place.min, galley, color);
}

/// Lo que dice una medición.
pub fn describe(measure: &Measure, field: &Field, lang: Lang) -> String {
    let distance = measure.from.distance(measure.to);
    if measure.round {
        return format!("{} {distance:.0} m", lang.of(("radius", "radio")));
    }
    let height = |at: Vec2| field.ground.height(at.x, at.y);
    let climb = height(measure.to) - height(measure.from);
    let way = bearing(measure.from, measure.to).round() % 360.0;
    lang.of((
        format!("{distance:.0} m · heading {way:03.0}° · {climb:+.0} m in height"),
        format!("{distance:.0} m · rumbo {way:03.0}° · {climb:+.0} m de altura"),
    ))
}

fn measures(editor: &Editor, painter: &Painter) {
    let view = editor.view;
    for measure in &editor.measures {
        let (from, to) = (view.to_screen(measure.from), view.to_screen(measure.to));
        let color = Color32::from_rgb(255, 236, 130);
        for (stroke, dot) in [(Stroke::new(4.0, Color32::from_black_alpha(130)), 4.5), (Stroke::new(1.8, color), 3.5)] {
            if measure.round {
                painter.circle_stroke(from, from.distance(to), stroke);
            }
            painter.line_segment([from, to], stroke);
            painter.circle_filled(from, dot, stroke.color);
            painter.circle_filled(to, dot, stroke.color);
        }
        let middle = from + (to - from) / 2.0;
        tag(painter, middle - vec2(0.0, 9.0), Align2::CENTER_BOTTOM, &describe(measure, &editor.field, editor.lang), color);
    }
    // Mira para poner cosas con precisión.
    if let (Some(at), Tool::Ruler | Tool::Circle | Tool::Enemy | Tool::Player) = (editor.hover, editor.tool) {
        painter.rect_stroke(Rect::from_center_size(view.to_screen(at), Vec2::splat(5.0)), 0.0, (1.0, ACCENT), StrokeKind::Middle);
    }
}
