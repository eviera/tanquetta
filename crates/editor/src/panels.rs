//! Menú, barra de herramientas, panel de la derecha, ficha de cada tanque y avisos.

use std::sync::Arc;

use eframe::egui::{
    Align, Align2, Area, Button, CentralPanel, Checkbox, Color32, Context, DragValue, Frame, Grid, Id, Layout, Margin, Modal,
    Panel, Pos2, RichText, ScrollArea, Slider, TextEdit, Ui, Vec2, Window, vec2,
};
use map::{Model, Motion, SIZE, Unit, Who};

use crate::{
    canvas::describe,
    editor::{Card, Editor, Request, Tool, card_width},
    relief::{Style, contour_step, probe},
    theme::{self, ACCENT, DIM, Icon, WARNING, icon_button},
    view::{coordinates, square},
};

fn title(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(13.0).strong().color(ACCENT));
}

pub fn menu_bar(editor: &mut Editor, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let mac = cfg!(target_os = "macos");
    let keys = |key: &str| if mac { format!("⌘{key}") } else { format!("Ctrl+{key}") };
    Panel::top("menú").frame(bar_frame()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("EDITOR DE MAPAS").strong().size(14.0).color(ACCENT));
            ui.add_space(12.0);
            ui.menu_button("Archivo", |ui| {
                if ui.add(Button::new("Nuevo").shortcut_text(keys("N"))).clicked() {
                    editor.request(&ctx, Request::New);
                }
                if ui.add(Button::new("Abrir…").shortcut_text(keys("O"))).clicked() {
                    editor.request(&ctx, Request::Open);
                }
                ui.menu_button("Abrir guardado", |ui| {
                    let maps = map::saved();
                    if maps.is_empty() {
                        ui.weak("Todavía no hay mapas guardados");
                    }
                    for path in maps {
                        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        if ui.button(name).clicked() {
                            editor.request(&ctx, Request::OpenFile(path));
                        }
                    }
                });
                if ui.button("Abrir una copia del mapa de la demo").clicked() {
                    editor.request(&ctx, Request::OpenDemo);
                }
                ui.separator();
                if ui.add(Button::new("Guardar").shortcut_text(keys("S"))).clicked() {
                    editor.save(&ctx, false);
                }
                if ui.add(Button::new("Guardar como…").shortcut_text(keys(if mac { "⇧S" } else { "Mayús+S" }))).clicked() {
                    editor.save(&ctx, true);
                }
                ui.separator();
                if ui.add(Button::new("Salir").shortcut_text(keys("Q"))).clicked() {
                    editor.request(&ctx, Request::Quit);
                }
            });
            ui.menu_button("Editar", |ui| {
                if ui.add_enabled(editor.can_undo(), Button::new("Deshacer").shortcut_text(keys("Z"))).clicked() {
                    editor.undo();
                }
                let redo = Button::new("Rehacer").shortcut_text(keys(if mac { "⇧Z" } else { "Y" }));
                if ui.add_enabled(editor.can_redo(), redo).clicked() {
                    editor.redo();
                }
                ui.separator();
                let enemy = editor.selected.filter(|who| *who != Who::Player);
                if ui.add_enabled(enemy.is_some(), Button::new("Duplicar tanque").shortcut_text(keys("D"))).clicked()
                    && let Some(who) = enemy
                {
                    editor.duplicate(who);
                }
                if ui.add_enabled(enemy.is_some(), Button::new("Borrar tanque").shortcut_text("Supr")).clicked()
                    && let Some(who) = enemy
                {
                    editor.remove(who);
                }
                if ui.add_enabled(!editor.measures.is_empty(), Button::new("Borrar mediciones")).clicked() {
                    editor.measures.clear();
                    editor.gesture = crate::canvas::Gesture::None;
                }
            });
            ui.menu_button("Ver", |ui| {
                if ui.add(Button::new("Mapa entero").shortcut_text("F")).clicked() {
                    editor.view.fit();
                }
                ui.separator();
                ui.checkbox(&mut editor.show_grid, "Cuadrícula");
                ui.checkbox(&mut editor.show_plants, "Rocas y plantas");
                ui.separator();
                ui.checkbox(&mut editor.fingers_zoom, "Dos dedos en el pad: acercar en vez de correr");
            });
            if ui.button("Ayuda").clicked() {
                editor.help = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let name = editor.path.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned());
                let name = name.unwrap_or_else(|| "todavía sin archivo".into());
                ui.weak(if editor.changed() { format!("{name} · cambios sin guardar") } else { name });
            });
        });
    });
}

fn bar_frame() -> Frame {
    Frame::new().fill(theme::PANEL).inner_margin(Margin::symmetric(10, 5))
}

pub fn status_bar(editor: &mut Editor, ui: &mut Ui) {
    Panel::bottom("estado").frame(bar_frame()).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (style, name, hint) in [
                (Style::Relief, "Relieve", "Colores según la altura, con curvas de nivel"),
                (Style::Satellite, "Satélite", "Parecido a como se ve en el juego"),
                (Style::Slopes, "Pendientes", "Verde: se anda bien. Amarillo: cuesta. Rojo: un tanque no sube"),
            ] {
                ui.selectable_value(&mut editor.style, style, name).on_hover_text(hint);
            }
            ui.separator();
            // Ancho fijo por dato: así los números no bailan al mover el mouse.
            let cell = |ui: &mut Ui, width: f32, name: &str, value: String| {
                ui.allocate_ui_with_layout(vec2(width, 18.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(width);
                    ui.weak(name);
                    ui.monospace(value);
                });
            };
            if let Some(at) = editor.hover {
                let ((east, north), (height, slope)) = (coordinates(at), probe(&editor.field, at));
                cell(ui, 78.0, "Cuadro", square(at));
                cell(ui, 142.0, "Coord.", format!("{east:04.0} E {north:04.0} N"));
                cell(ui, 82.0, "Altura", format!("{height:.0} m"));
                cell(ui, 92.0, "Pendiente", format!("{slope:.0}°"));
            } else {
                ui.weak("Pasá el puntero por el mapa para ver las coordenadas");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if editor.workshop.busy() {
                    ui.spinner();
                    ui.weak("Generando el terreno…");
                } else if editor.style != Style::Satellite {
                    ui.weak(format!("Curvas cada {:.0} m", contour_step(editor.view.scale)));
                }
            });
        });
    });
}

pub fn tool_bar(editor: &mut Editor, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let frame = Frame::new().fill(theme::PANEL).inner_margin(Margin::symmetric(8, 6));
    Panel::left("herramientas").resizable(false).exact_size(50.0).frame(frame).show(ui, |ui| {
        ScrollArea::vertical().scroll_bar_visibility(eframe::egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let group = |ui: &mut Ui, name: &str| {
                    ui.add_space(3.0);
                    ui.add(eframe::egui::Label::new(RichText::new(name).size(8.5).color(DIM)).extend());
                };
                group(ui, "MAPA");
                if icon_button(ui, Icon::New, false, true, "Mapa nuevo").clicked() {
                    editor.request(&ctx, Request::New);
                }
                if icon_button(ui, Icon::Open, false, true, "Abrir un mapa").clicked() {
                    editor.request(&ctx, Request::Open);
                }
                if icon_button(ui, Icon::Save, false, true, "Guardar").clicked() {
                    editor.save(&ctx, false);
                }
                if icon_button(ui, Icon::Dice, false, true, "Generar otro terreno al azar (G)").clicked() {
                    editor.generate();
                }
                group(ui, "TANQUES");
                for (icon, tool, hint) in [
                    (Icon::Pointer, Tool::Select, "Elegir, mover y girar (V)\nArrastrar el fondo corre el mapa"),
                    (Icon::OwnTank, Tool::Player, "Ubicar mi tanque (P)\nClic para ponerlo; arrastrando, se orienta"),
                    (Icon::EnemyTank, Tool::Enemy, "Agregar enemigos (E)\nClic para poner cada uno; arrastrando, se orienta"),
                ] {
                    if icon_button(ui, icon, editor.tool == tool, true, hint).clicked() {
                        editor.tool = tool;
                    }
                }
                let enemy = editor.selected.filter(|who| *who != Who::Player);
                if icon_button(ui, Icon::Trash, false, enemy.is_some(), "Borrar el enemigo elegido (Supr)").clicked()
                    && let Some(who) = enemy
                {
                    editor.remove(who);
                }
                group(ui, "MEDIR");
                for (icon, tool, hint) in
                    [(Icon::Ruler, Tool::Ruler, "Medir una distancia (R)"), (Icon::Circle, Tool::Circle, "Medir un radio (C)")]
                {
                    if icon_button(ui, icon, editor.tool == tool, true, hint).clicked() {
                        editor.tool = tool;
                    }
                }
                group(ui, "VER");
                if icon_button(ui, Icon::Fit, false, true, "Ver el mapa entero (F)").clicked() {
                    editor.view.fit();
                }
                if icon_button(ui, Icon::Undo, false, editor.can_undo(), "Deshacer").clicked() {
                    editor.undo();
                }
                if icon_button(ui, Icon::Redo, false, editor.can_redo(), "Rehacer").clicked() {
                    editor.redo();
                }
                group(ui, "JUGAR");
                if icon_button(ui, Icon::Play, false, !editor.playing(), "Jugar este mapa").clicked() {
                    editor.play(&ctx);
                }
            },
        );
    });
}

pub fn side_panel(editor: &mut Editor, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let frame = Frame::new().fill(theme::PANEL).inner_margin(Margin::same(12));
    Panel::right("mapa").resizable(false).exact_size(292.0).frame(frame).show(ui, |ui| {
        Panel::bottom("jugar").frame(Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO })).show(ui, |ui| {
            let text = if editor.playing() { "El juego está abierto" } else { "Jugar este mapa" };
            let button = Button::new(RichText::new(text).size(15.0).strong()).fill(Color32::from_rgb(36, 104, 134));
            ui.add_enabled_ui(!editor.playing(), |ui| {
                if ui.add_sized(vec2(ui.available_width(), 34.0), button).clicked() {
                    editor.play(&ctx);
                }
            });
        });
        CentralPanel::no_frame().show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                title(ui, "NOMBRE");
                ui.add(TextEdit::singleline(&mut editor.map.name).desired_width(f32::INFINITY).char_limit(60));
                terrain_section(editor, ui);
                units_section(editor, ui);
                problems_section(editor, ui);
            });
        });
    });
}

fn terrain_section(editor: &mut Editor, ui: &mut Ui) {
    title(ui, "TERRENO");
    let button = Button::new(RichText::new("Generar otro al azar").size(14.0));
    if ui
        .add_sized(vec2(ui.available_width(), 28.0), button)
        .on_hover_text("Reparte de nuevo cerros, cordilleras, ondulaciones y cauces (G)")
        .clicked()
    {
        editor.generate();
    }
    Grid::new("terreno").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label("Número");
        let land = &mut editor.map.land;
        let mut seed = land.seed;
        let hint = "Con el mismo número sale siempre el mismo terreno";
        if ui.add(DragValue::new(&mut seed).range(0..=999_999).speed(0.05)).on_hover_text(hint).changed() {
            land.reseed(seed);
        }
        ui.end_row();
        ui.label("Cerros");
        let mut count = land.djebels.len();
        if ui.add(DragValue::new(&mut count).range(0..=6).speed(0.03)).changed() {
            land.set_djebels(count);
        }
        ui.end_row();
        ui.spacing_mut().slider_width = 118.0;
        for (name, value, most) in [
            ("Montañas", &mut land.mountains, 2.0),
            ("Ondulaciones", &mut land.waves, 2.5),
            ("Cauces secos", &mut land.wadis, 2.5),
            ("Rocas", &mut land.rocks, 3.0),
            ("Plantas", &mut land.plants, 3.0),
        ] {
            ui.label(name);
            let mut share = *value * 100.0;
            if ui.add(Slider::new(&mut share, 0.0..=most * 100.0).step_by(5.0).suffix(" %")).changed() {
                *value = share / 100.0;
            }
            ui.end_row();
        }
    });
}

fn units_section(editor: &mut Editor, ui: &mut Ui) {
    title(ui, "TANQUES");
    let rows: Vec<(Who, String, String)> = editor
        .map
        .units()
        .map(|(who, unit)| {
            let state = match unit.motion {
                _ if unit.wrecked() => "carcasa",
                Motion::Patrol(_) => "móvil",
                Motion::Fixed if who == Who::Player => "",
                Motion::Fixed => "fijo",
            };
            (who, editor.name_of(who), format!("{state}  {}", square(unit.at.into())))
        })
        .collect();
    for (who, name, state) in rows {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), eframe::egui::Sense::click());
        let fill = match (editor.selected == Some(who), response.hovered()) {
            (true, _) => Color32::from_rgb(36, 104, 134),
            (_, true) => Color32::from_rgb(56, 75, 92),
            _ => Color32::TRANSPARENT,
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, fill);
        let color = match who {
            _ if state.starts_with("carcasa") => theme::WRECK,
            Who::Player => theme::OWN,
            Who::Enemy(_) => theme::ENEMY,
        };
        painter.circle(rect.left_center() + vec2(11.0, 0.0), 5.0, color, (1.0, Color32::BLACK));
        let font = eframe::egui::FontId::proportional(13.0);
        painter.text(rect.left_center() + vec2(24.0, 0.0), Align2::LEFT_CENTER, name, font.clone(), theme::TEXT);
        painter.text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, state, font, DIM);
        let response = response.on_hover_text("Clic para elegirlo, doble clic para verlo de cerca, clic derecho para su ficha");
        if response.clicked() {
            editor.selected = Some(who);
        }
        if response.double_clicked()
            && let Some(unit) = editor.map.unit(who)
        {
            editor.view.look_at(unit.at.into());
        }
        if response.secondary_clicked() {
            editor.open_card(Card::Unit(who), rect.left_top());
        }
    }
    if editor.map.enemies.is_empty() {
        ui.weak("Sin enemigos. Agregalos con el tanque rojo de la izquierda.");
    }
}

fn problems_section(editor: &mut Editor, ui: &mut Ui) {
    // Mientras se genera otro terreno, el que está a la vista es el anterior.
    let field = Arc::clone(&editor.field);
    let problems = editor.map.problems(&field.ground);
    if problems.is_empty() || editor.workshop.busy() {
        return;
    }
    title(ui, "PARA REVISAR");
    for problem in problems {
        let text = match problem.who {
            Some(who) => format!("{}: {}", editor.name_of(who), problem.text),
            None => {
                let mut letters = problem.text.chars();
                letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
            }
        };
        let label = eframe::egui::Label::new(RichText::new(text).color(WARNING)).wrap().sense(eframe::egui::Sense::click());
        if ui.add(label).clicked()
            && let Some(unit) = problem.who.and_then(|who| editor.map.unit(who))
        {
            editor.view.look_at(unit.at.into());
            editor.selected = problem.who;
        }
    }
}

/// La ficha del clic derecho.
pub fn card(editor: &mut Editor, ctx: &Context) {
    let Some((card, at, number)) = editor.card else { return };
    let heading = match card {
        Card::Unit(who) => editor.name_of(who),
        Card::Measure(_) => "Medición".into(),
        Card::Spot(at) => format!("Cuadro {}", square(at)),
    };
    let mut open = true;
    Window::new(RichText::new(heading).strong().color(ACCENT))
        .id(Id::unique(("ficha", number)))
        .open(&mut open)
        .default_pos(at)
        .default_size(vec2(card_width(card), 100.0))
        .collapsible(false)
        .resizable(false)
        .constrain_to(editor.view.rect.shrink(4.0))
        .show(ctx, |ui| {
            ui.set_width(card_width(card));
            match card {
                Card::Unit(who) => unit_card(editor, ui, who),
                Card::Measure(index) => measure_card(editor, ui, index),
                Card::Spot(at) => spot_card(editor, ui, at),
            }
        });
    // Un botón de la ficha puede haberla cambiado por otra.
    if !open && editor.card.is_some_and(|(.., current)| current == number) {
        editor.card = None;
    }
}

fn spot_card(editor: &mut Editor, ui: &mut Ui, at: Vec2) {
    let ((east, north), (height, slope)) = (coordinates(at), probe(&editor.field, at));
    ui.weak(format!("{east:04.0} E  {north:04.0} N · {height:.0} m de altura · {slope:.0}°"));
    let wide = |text: &str| Button::new(text.to_string()).min_size(vec2(220.0, 24.0));
    if ui.add(wide("Poner un Sherman acá")).clicked() {
        let who = editor.place(Model::Sherman, at);
        editor.selected = Some(who);
        editor.card = None;
    }
    if ui.add(wide("Traer mi tanque acá")).clicked() {
        let who = editor.place(editor.map.player.model, at);
        editor.selected = Some(who);
        editor.card = None;
    }
}

fn measure_card(editor: &mut Editor, ui: &mut Ui, index: usize) {
    let Some(measure) = editor.measures.get_mut(index) else { return editor.card = None };
    ui.label(describe(measure, &editor.field));
    if measure.round {
        let way = measure.to - measure.from;
        let mut radius = way.length();
        ui.horizontal(|ui| {
            ui.label("Radio");
            if ui.add(DragValue::new(&mut radius).range(1.0..=SIZE).suffix(" m").max_decimals(0)).changed() {
                let way = if way == Vec2::ZERO { vec2(1.0, 0.0) } else { way.normalized() };
                measure.to = measure.from + way * radius;
            }
        });
    }
    if ui.button("Borrar").clicked() {
        editor.measures.remove(index);
        editor.card = None;
    }
}

fn unit_card(editor: &mut Editor, ui: &mut Ui, who: Who) {
    let Some(unit) = editor.map.unit_mut(who) else { return editor.card = None };
    let own = who == Who::Player;
    ui.spacing_mut().slider_width = 130.0;
    ui.weak(&unit.model.sheet().name);
    Grid::new("datos").num_columns(2).spacing(vec2(12.0, 7.0)).show(ui, |ui| {
        ui.label("Posición");
        ui.horizontal(|ui| {
            let edge = SIZE / 2.0 - map::EDGE;
            let (mut east, mut north) = coordinates(unit.at.into());
            let range = edge..=SIZE - edge;
            let a = ui.add(DragValue::new(&mut east).range(range.clone()).max_decimals(0).suffix(" E"));
            let b = ui.add(DragValue::new(&mut north).range(range).max_decimals(0).suffix(" N"));
            if a.changed() || b.changed() {
                unit.at = crate::editor::map_point(vec2(east - SIZE / 2.0, SIZE / 2.0 - north));
            }
        });
        ui.end_row();
        ui.label("Rumbo");
        ui.horizontal(|ui| {
            let mut heading = unit.heading;
            if ui.add(DragValue::new(&mut heading).max_decimals(0).suffix("°")).changed() {
                unit.heading = heading.rem_euclid(360.0);
            }
            ui.weak("torreta");
            ui.add(DragValue::new(&mut unit.turret).range(-180.0..=180.0).max_decimals(0).suffix("°"))
                .on_hover_text("Respecto del casco. Positivo, hacia la derecha");
        });
        ui.end_row();
        if !own {
            ui.label("Estado");
            ui.add_enabled_ui(!unit.wrecked(), |ui| {
                ui.horizontal(|ui| {
                    let moving = matches!(unit.motion, Motion::Patrol(_));
                    if ui.selectable_label(!moving, "Fijo").clicked() {
                        unit.motion = Motion::Fixed;
                    }
                    if ui.selectable_label(moving, "Móvil").clicked() && !moving {
                        unit.motion = Motion::Patrol(60.0);
                    }
                });
            });
            ui.end_row();
            if let (false, Motion::Patrol(radius)) = (unit.wrecked(), &mut unit.motion) {
                ui.label("Zona");
                ui.add(Slider::new(radius, 25.0..=400.0).step_by(5.0).suffix(" m"))
                    .on_hover_text("Radio del círculo que recorre al azar");
                ui.end_row();
            }
        }
        ui.label("Daño inicial");
        let most = if own { 90.0 } else { 100.0 };
        ui.add(Slider::new(&mut unit.damage, 0.0..=most).step_by(5.0).fixed_decimals(0).suffix(" %"));
        ui.end_row();
    });
    if unit.wrecked() {
        ui.weak("Con 100 % es una carcasa quemada: sirve de cobertura.");
    } else if !own {
        ui.add(Checkbox::new(&mut unit.objective, "Hay que destruirlo para ganar"));
    }
    if !unit.wrecked() {
        ammunition(ui, unit, own);
    }
    if !own {
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Duplicar").clicked() {
                editor.duplicate(who);
            }
            if ui.button("Borrar").clicked() {
                editor.remove(who);
            }
        });
    }
}

fn ammunition(ui: &mut Ui, unit: &mut Unit, own: bool) {
    for stowage in &unit.model.sheet().stowage {
        let total: u32 = stowage.loads.iter().map(|load| unit.rounds(&load.name)).sum();
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(&stowage.weapon).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.weak(format!("{total} de {}", stowage.capacity)));
        });
        for load in &stowage.loads {
            ui.horizontal(|ui| {
                ui.label(&load.name);
                ui.weak(&load.about);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let step = stowage.step;
                    let count = unit.rounds(&load.name);
                    // Se cambia de a cargadores enteros; no pasa de lo que entra en el tanque.
                    let more = ui.add_enabled(total + step <= stowage.capacity, Button::new("+").min_size(vec2(22.0, 0.0)));
                    if more.on_disabled_hover_text("No entra más: primero sacá de otra munición").clicked() {
                        unit.set_rounds(stowage, &load.name, count + step);
                    }
                    let mut wanted = count;
                    if ui.add(DragValue::new(&mut wanted).range(0..=stowage.capacity).speed(step as f32 * 0.12)).changed() {
                        unit.set_rounds(stowage, &load.name, wanted);
                    }
                    if ui.add_enabled(count > 0, Button::new("−").min_size(vec2(22.0, 0.0))).clicked() {
                        unit.set_rounds(stowage, &load.name, count.saturating_sub(step));
                    }
                });
            });
        }
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(!unit.ammo.is_empty(), Button::new("Dotación normal").small()).clicked() {
            unit.ammo.clear();
        }
        if ui.add(Button::new("Vaciar todo").small()).clicked() {
            for stowage in &unit.model.sheet().stowage {
                for load in &stowage.loads {
                    unit.set_rounds(stowage, &load.name, 0);
                }
            }
        }
    });
    if !own {
        ui.weak("Todavía no disparan. Sin tiros de cañón, no explota.");
    }
}

pub fn dialogs(editor: &mut Editor, ctx: &Context) {
    notice(editor, ctx);
    if editor.help {
        help(editor, ctx);
    }
    let Some(request) = editor.asking.clone() else { return };
    let mut answer = None;
    let modal = Modal::new(Id::unique("sin guardar")).show(ctx, |ui| {
        ui.set_width(330.0);
        ui.label(RichText::new("Hay cambios sin guardar").strong().size(15.0));
        ui.label(format!("¿Guardar «{}» antes de seguir?", editor.map.name));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (text, choice) in [("Guardar", 0), ("No guardar", 1), ("Cancelar", 2)] {
                if ui.button(text).clicked() {
                    answer = Some(choice);
                }
            }
        });
    });
    match answer {
        Some(0) => {
            if editor.save(ctx, false) {
                editor.fulfil(ctx, request);
            }
        }
        Some(1) => editor.fulfil(ctx, request),
        Some(_) => editor.asking = None,
        None if modal.should_close() => editor.asking = None,
        None => {}
    }
}

fn notice(editor: &mut Editor, ctx: &Context) {
    let now = ctx.input(|input| input.time);
    let Some(notice) = &editor.notice else { return };
    if now > notice.until {
        editor.notice = None;
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_secs_f64((notice.until - now).max(0.05)));
    let (color, text) = (if notice.error { WARNING } else { ACCENT }, notice.text.clone());
    let place: Pos2 = editor.view.rect.center_bottom() - vec2(0.0, 22.0);
    let area = Area::new(Id::unique("aviso")).fixed_pos(place).pivot(Align2::CENTER_BOTTOM);
    area.show(ctx, |ui| {
        Frame::popup(ui.style()).stroke((1.0, color)).show(ui, |ui| {
            ui.set_max_width(560.0);
            ui.label(RichText::new(text).size(14.0));
        });
    });
}

fn help(editor: &mut Editor, ctx: &Context) {
    let modal = Modal::new(Id::unique("ayuda")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(RichText::new("Cómo se usa").strong().size(16.0).color(ACCENT));
        Grid::new("ayuda").num_columns(2).spacing(vec2(18.0, 7.0)).show(ui, |ui| {
            for (what, how) in [
                ("Acercar y alejar", "Rueda del mouse, pellizcar en el pad, o + y −"),
                (
                    "Correr el mapa",
                    "Arrastrar el fondo, dos dedos en el pad, o las flechas.\nCon otra herramienta: espacio y arrastrar",
                ),
                ("Mover un tanque", "Arrastrarlo"),
                ("Girar un tanque", "Elegirlo y arrastrar el punto celeste que tiene adelante"),
                ("Ficha de un tanque", "Clic derecho: estado, daño, munición"),
                ("Agregar algo en un lugar", "Clic derecho sobre el terreno"),
                (
                    "Medir",
                    "Arrastrar de un punto al otro, o un clic en cada uno.\nSi se empieza sobre un tanque, mide desde su centro",
                ),
                ("Corregir o borrar una medición", "Arrastrar su punta; clic derecho para borrarla"),
                ("Herramientas", "V elegir · P mi tanque · E enemigos · R distancia · C radio"),
                ("Terreno nuevo", "G"),
                ("Ver el mapa entero", "F"),
                ("Dejar lo que se estaba haciendo", "Esc"),
            ] {
                ui.label(RichText::new(what).strong());
                ui.label(how);
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.weak("Los mapas se guardan en la carpeta «maps». Para jugar uno desde la terminal: --map y su nombre.");
        ui.vertical_centered(|ui| ui.button("Cerrar").clicked()).inner
    });
    if modal.inner || modal.should_close() {
        editor.help = false;
    }
}
