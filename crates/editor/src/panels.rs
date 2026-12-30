//! Menú, barra de herramientas, panel de la derecha, ficha de cada tanque y avisos.

use std::sync::Arc;

use common::{Lang, Pair};
use eframe::egui::{
    Align, Align2, Area, Button, CentralPanel, Checkbox, Color32, ComboBox, Context, DragValue, Frame, Grid, Id, Layout, Margin,
    Modal, Panel, Pos2, RichText, ScrollArea, Slider, TextEdit, Ui, Vec2, Window, vec2,
};
use map::{Climate, Model, Motion, SIZE, Skill, Town, Unit, Who};

use crate::{
    canvas::describe,
    editor::{Card, Editor, Request, Tool, card_width},
    relief::{Style, contour_step, probe},
    sky,
    theme::{self, ACCENT, DIM, Icon, WARNING, icon_button},
    view::{coordinates, square},
};

pub fn title(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(13.0).strong().color(ACCENT));
}

pub fn menu_bar(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
    let ctx = ui.ctx().clone();
    let mac = cfg!(target_os = "macos");
    let keys = |key: &str| if mac { format!("⌘{key}") } else { format!("Ctrl+{key}") };
    Panel::top("menú").frame(bar_frame()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(lang.of(("MAP EDITOR", "EDITOR DE MAPAS"))).strong().size(14.0).color(ACCENT));
            ui.add_space(12.0);
            ui.menu_button(lang.of(("File", "Archivo")), |ui| {
                if ui.add(Button::new(lang.of(("New", "Nuevo"))).shortcut_text(keys("N"))).clicked() {
                    editor.starting = true;
                }
                if ui.add(Button::new(lang.of(("Open…", "Abrir…"))).shortcut_text(keys("O"))).clicked() {
                    editor.request(&ctx, Request::Open);
                }
                ui.menu_button(lang.of(("Open saved", "Abrir guardado")), |ui| {
                    let maps = map::saved();
                    if maps.is_empty() {
                        ui.weak(lang.of(("There are no saved maps yet", "Todavía no hay mapas guardados")));
                    }
                    for path in maps {
                        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        if ui.button(name).clicked() {
                            editor.request(&ctx, Request::OpenFile(path));
                        }
                    }
                });
                if ui.button(lang.of(("Open a copy of the demo map", "Abrir una copia del mapa de la demo"))).clicked() {
                    editor.request(&ctx, Request::OpenDemo);
                }
                ui.separator();
                if ui.add(Button::new(lang.of(("Save", "Guardar"))).shortcut_text(keys("S"))).clicked() {
                    editor.save(&ctx, false);
                }
                if ui
                    .add(Button::new(lang.of(("Save as…", "Guardar como…"))).shortcut_text(keys(if mac {
                        "⇧S"
                    } else {
                        lang.of(("Shift+S", "Mayús+S"))
                    })))
                    .clicked()
                {
                    editor.save(&ctx, true);
                }
                let rebuild = ui.button(lang.of(("Rebuild the minimap", "Reconstruir el minimapa"))).on_hover_text(lang.of((
                    "The game's minimap is kept as an image next to the map. Saving already updates it if the terrain or the town changed",
                    "El minimapa del juego se guarda como imagen al lado del mapa. Al guardar ya se actualiza si cambió el terreno o el pueblo",
                )));
                if rebuild.clicked() {
                    editor.rebuild_minimap(&ctx);
                }
                ui.separator();
                if ui.add(Button::new(lang.of(("Quit", "Salir"))).shortcut_text(keys("Q"))).clicked() {
                    editor.request(&ctx, Request::Quit);
                }
            });
            ui.menu_button(lang.of(("Edit", "Editar")), |ui| {
                if ui
                    .add_enabled(editor.can_undo(), Button::new(lang.of(("Undo", "Deshacer"))).shortcut_text(keys("Z")))
                    .clicked()
                {
                    editor.undo();
                }
                let redo = Button::new(lang.of(("Redo", "Rehacer"))).shortcut_text(keys(if mac { "⇧Z" } else { "Y" }));
                if ui.add_enabled(editor.can_redo(), redo).clicked() {
                    editor.redo();
                }
                ui.separator();
                let enemy = editor.selected.filter(|who| *who != Who::Player);
                if ui
                    .add_enabled(
                        enemy.is_some(),
                        Button::new(lang.of(("Duplicate tank", "Duplicar tanque"))).shortcut_text(keys("D")),
                    )
                    .clicked()
                    && let Some(who) = enemy
                {
                    editor.duplicate(who);
                }
                if ui
                    .add_enabled(
                        enemy.is_some(),
                        Button::new(lang.of(("Delete tank", "Borrar tanque"))).shortcut_text(lang.of(("Del", "Supr"))),
                    )
                    .clicked()
                    && let Some(who) = enemy
                {
                    editor.remove(who);
                }
                if ui
                    .add_enabled(!editor.measures.is_empty(), Button::new(lang.of(("Delete measurements", "Borrar mediciones"))))
                    .clicked()
                {
                    editor.measures.clear();
                    editor.gesture = crate::canvas::Gesture::None;
                }
            });
            ui.menu_button(lang.of(("View", "Ver")), |ui| {
                if ui.add(Button::new(lang.of(("Whole map", "Mapa entero"))).shortcut_text("F")).clicked() {
                    editor.view.fit();
                }
                ui.separator();
                ui.checkbox(&mut editor.show_grid, lang.of(("Grid", "Cuadrícula")));
                ui.checkbox(&mut editor.show_plants, lang.of(("Rocks and plants", "Rocas y plantas")));
                ui.separator();
                ui.checkbox(
                    &mut editor.fingers_zoom,
                    lang.of((
                        "Two fingers on the trackpad: zoom instead of pan",
                        "Dos dedos en el pad: acercar en vez de correr",
                    )),
                );
            });
            ui.menu_button(lang.of(("Language", "Idioma")), |ui| {
                for (choice, name) in [(Lang::English, "English"), (Lang::Spanish, "Español")] {
                    if ui.radio(lang == choice, name).clicked() {
                        editor.speak(&ctx, choice);
                        ui.close();
                    }
                }
            });
            if ui.button(lang.of(("Help", "Ayuda"))).clicked() {
                editor.help = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let name = editor.path.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned());
                let name = name.unwrap_or_else(|| lang.of(("no file yet", "todavía sin archivo")).into());
                ui.weak(if editor.changed() {
                    format!("{name} · {}", lang.of(("unsaved changes", "cambios sin guardar")))
                } else {
                    name
                });
            });
        });
    });
}

fn bar_frame() -> Frame {
    Frame::new().fill(theme::PANEL).inner_margin(Margin::symmetric(10, 5))
}

pub fn status_bar(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
    Panel::bottom("estado").frame(bar_frame()).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (style, name, hint) in [
                (
                    Style::Relief,
                    lang.of(("Relief", "Relieve")),
                    lang.of(("Colored by height, with contour lines", "Colores según la altura, con curvas de nivel")),
                ),
                (
                    Style::Satellite,
                    lang.of(("Satellite", "Satélite")),
                    lang.of(("Close to what you see in the game", "Parecido a como se ve en el juego")),
                ),
                (
                    Style::Slopes,
                    lang.of(("Slopes", "Pendientes")),
                    lang.of((
                        "Green: easy going. Yellow: hard going. Red: a tank cannot climb it",
                        "Verde: se anda bien. Amarillo: cuesta. Rojo: un tanque no sube",
                    )),
                ),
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
                cell(ui, 78.0, lang.of(("Square", "Cuadro")), square(at));
                cell(ui, 142.0, "Coord.", format!("{east:04.0} E {north:04.0} N"));
                cell(ui, 82.0, lang.of(("Height", "Altura")), format!("{height:.0} m"));
                cell(ui, 92.0, lang.of(("Slope", "Pendiente")), format!("{slope:.0}°"));
            } else {
                ui.weak(lang.of((
                    "Move the pointer over the map to see the coordinates",
                    "Pasá el puntero por el mapa para ver las coordenadas",
                )));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if editor.workshop.busy() {
                    ui.spinner();
                    ui.weak(lang.of(("Generating the terrain…", "Generando el terreno…")));
                } else if editor.style != Style::Satellite {
                    ui.weak(format!("{} {:.0} m", lang.of(("Contours every", "Curvas cada")), contour_step(editor.view.scale)));
                }
            });
        });
    });
}

pub fn tool_bar(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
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
                group(ui, lang.of(("MAP", "MAPA")));
                if icon_button(ui, Icon::New, false, true, lang.of(("New map", "Mapa nuevo"))).clicked() {
                    editor.starting = true;
                }
                if icon_button(ui, Icon::Open, false, true, lang.of(("Open a map", "Abrir un mapa"))).clicked() {
                    editor.request(&ctx, Request::Open);
                }
                if icon_button(ui, Icon::Save, false, true, lang.of(("Save", "Guardar"))).clicked() {
                    editor.save(&ctx, false);
                }
                if icon_button(
                    ui,
                    Icon::Dice,
                    false,
                    true,
                    lang.of(("Generate another random terrain (G)", "Generar otro terreno al azar (G)")),
                )
                .clicked()
                {
                    editor.generate();
                }
                group(ui, lang.of(("TANKS", "TANQUES")));
                for (icon, tool, hint) in [
                    (
                        Icon::Pointer,
                        Tool::Select,
                        lang.of((
                            "Select, move and turn (V)\nDrag the background to pan the map",
                            "Elegir, mover y girar (V)\nArrastrar el fondo corre el mapa",
                        )),
                    ),
                    (
                        Icon::OwnTank,
                        Tool::Player,
                        lang.of((
                            "Place my tank (P)\nClick to place it; drag to set its heading",
                            "Ubicar mi tanque (P)\nClic para ponerlo; arrastrando, se orienta",
                        )),
                    ),
                    (
                        Icon::EnemyTank,
                        Tool::Enemy,
                        lang.of((
                            "Add enemies (E)\nClick to place each one; drag to set its heading",
                            "Agregar enemigos (E)\nClic para poner cada uno; arrastrando, se orienta",
                        )),
                    ),
                ] {
                    if icon_button(ui, icon, editor.tool == tool, true, hint).clicked() {
                        editor.tool = tool;
                    }
                }
                let enemy = editor.selected.filter(|who| *who != Who::Player);
                if icon_button(
                    ui,
                    Icon::Trash,
                    false,
                    enemy.is_some(),
                    lang.of(("Delete the selected enemy (Del)", "Borrar el enemigo elegido (Supr)")),
                )
                .clicked()
                    && let Some(who) = enemy
                {
                    editor.remove(who);
                }
                group(ui, lang.of(("MEASURE", "MEDIR")));
                for (icon, tool, hint) in [
                    (Icon::Ruler, Tool::Ruler, lang.of(("Measure a distance (R)", "Medir una distancia (R)"))),
                    (Icon::Circle, Tool::Circle, lang.of(("Measure a radius (C)", "Medir un radio (C)"))),
                ] {
                    if icon_button(ui, icon, editor.tool == tool, true, hint).clicked() {
                        editor.tool = tool;
                    }
                }
                group(ui, lang.of(("VIEW", "VER")));
                if icon_button(ui, Icon::Fit, false, true, lang.of(("See the whole map (F)", "Ver el mapa entero (F)"))).clicked()
                {
                    editor.view.fit();
                }
                if icon_button(ui, Icon::Undo, false, editor.can_undo(), lang.of(("Undo", "Deshacer"))).clicked() {
                    editor.undo();
                }
                if icon_button(ui, Icon::Redo, false, editor.can_redo(), lang.of(("Redo", "Rehacer"))).clicked() {
                    editor.redo();
                }
                group(ui, lang.of(("PLAY", "JUGAR")));
                if icon_button(ui, Icon::Play, false, !editor.playing(), lang.of(("Play this map", "Jugar este mapa"))).clicked()
                {
                    editor.play(&ctx);
                }
            },
        );
    });
}

pub fn side_panel(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
    let ctx = ui.ctx().clone();
    let frame = Frame::new().fill(theme::PANEL).inner_margin(Margin::same(12));
    Panel::right("mapa").resizable(false).exact_size(292.0).frame(frame).show(ui, |ui| {
        Panel::bottom("jugar").frame(Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO })).show(ui, |ui| {
            let text = if editor.playing() {
                lang.of(("The game is open", "El juego está abierto"))
            } else {
                lang.of(("Play this map", "Jugar este mapa"))
            };
            let button = Button::new(RichText::new(text).size(15.0).strong()).fill(Color32::from_rgb(36, 104, 134));
            ui.add_enabled_ui(!editor.playing(), |ui| {
                if ui.add_sized(vec2(ui.available_width(), 34.0), button).clicked() {
                    editor.play(&ctx);
                }
            });
        });
        CentralPanel::no_frame().show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                title(ui, lang.of(("NAME", "NOMBRE")));
                ui.add(TextEdit::singleline(&mut editor.map.name).desired_width(f32::INFINITY).char_limit(60));
                units_section(editor, ui);
                sky::section(editor, ui);
                terrain_section(editor, ui);
                town_section(editor, ui);
                problems_section(editor, ui);
            });
        });
    });
}

fn terrain_section(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
    title(ui, lang.of(("TERRAIN", "TERRENO")));
    let button = Button::new(RichText::new(lang.of(("Generate a random one", "Generar otro al azar"))).size(14.0));
    if ui
        .add_sized(vec2(ui.available_width(), 28.0), button)
        .on_hover_text(lang.of((
            "Deals out hills, ranges, dunes and dry riverbeds again (G)",
            "Reparte de nuevo cerros, cordilleras, ondulaciones y cauces (G)",
        )))
        .clicked()
    {
        editor.generate();
    }
    Grid::new("terreno").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label(lang.of(("Number", "Número")));
        let land = &mut editor.map.land;
        let mut seed = land.seed;
        let hint =
            lang.of(("The same number always gives the same terrain", "Con el mismo número sale siempre el mismo terreno"));
        if ui.add(DragValue::new(&mut seed).range(0..=999_999).speed(0.05)).on_hover_text(hint).changed() {
            land.reseed(seed);
        }
        ui.end_row();
        ui.label(lang.of(("Landscape", "Paisaje")));
        ComboBox::from_id_salt("paisaje").width(118.0).selected_text(lang.of(land.climate.label())).show_ui(ui, |ui| {
            for climate in Climate::ALL {
                ui.selectable_value(&mut land.climate, climate, lang.of(climate.label()));
            }
        });
        ui.end_row();
        ui.label(lang.of(("Hills", "Cerros")));
        let mut count = land.djebels.len();
        if ui.add(DragValue::new(&mut count).range(0..=6).speed(0.03)).changed() {
            land.set_djebels(count);
        }
        ui.end_row();
        ui.spacing_mut().slider_width = 118.0;
        for (name, value, most) in [
            (lang.of(("Mountains", "Montañas")), &mut land.mountains, 2.0),
            (lang.of(("Undulations", "Ondulaciones")), &mut land.waves, 2.5),
            (lang.of(("Dry riverbeds", "Cauces secos")), &mut land.wadis, 2.5),
            (lang.of(("Rocks", "Rocas")), &mut land.rocks, 3.0),
            (lang.of(("Plants", "Plantas")), &mut land.plants, 3.0),
        ] {
            ui.label(name);
            let mut share = *value * 100.0;
            if ui.add(Slider::new(&mut share, 0.0..=most * 100.0).step_by(5.0).suffix(lang.of(("%", " %")))).changed() {
                *value = share / 100.0;
            }
            ui.end_row();
        }
    });
    editor.map.settle();
}

fn town_section(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
    title(ui, lang.of(("TOWN", "PUEBLO")));
    let mut there = editor.map.land.town.is_some();
    if ui.checkbox(&mut there, lang.of(("There is a town", "Hay un pueblo"))).changed() {
        editor.toggle_town();
    }
    let Some(town) = &mut editor.map.land.town else { return };
    let button = Button::new(lang.of(("Build a different one", "Armar otro distinto")));
    let hint = lang.of((
        "Same size and place, with other streets and other houses",
        "Del mismo tamaño y en el mismo lugar, con otras calles y otras casas",
    ));
    if ui.add_sized(vec2(ui.available_width(), 24.0), button).on_hover_text(hint).clicked() {
        town.seed = (town.seed + 1) % 1000;
    }
    Grid::new("pueblo").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label(lang.of(("Number", "Número")));
        let hint = lang.of(("The same number always gives the same town", "Con el mismo número sale siempre el mismo pueblo"));
        ui.add(DragValue::new(&mut town.seed).range(0..=999).speed(0.05)).on_hover_text(hint);
        ui.end_row();
        ui.label(lang.of(("Streets", "Calles")));
        ui.horizontal(|ui| {
            ui.add(DragValue::new(&mut town.streets.0).range(Town::STREETS).speed(0.03));
            ui.label("×");
            ui.add(DragValue::new(&mut town.streets.1).range(Town::STREETS).speed(0.03));
        });
        ui.end_row();
        ui.spacing_mut().slider_width = 118.0;
        ui.label(lang.of(("Winding", "Torcidas")));
        let mut share = town.winding * 100.0;
        let slider = Slider::new(&mut share, 0.0..=100.0).step_by(5.0).suffix(lang.of(("%", " %")));
        let hint = lang.of(("0 is a grid; 100, an old village", "0 es una cuadrícula; 100, un pueblo viejo"));
        if ui.add(slider).on_hover_text(hint).changed() {
            town.winding = share / 100.0;
        }
        ui.end_row();
        ui.label(lang.of(("Turn", "Giro")));
        ui.add(DragValue::new(&mut town.turn).range(0.0..=359.0).speed(0.5).fixed_decimals(0).suffix("°"));
        ui.end_row();
    });
    // Al agrandarlo o girarlo puede quedar fuera del mapa.
    town.tidy();
    ui.weak(lang.of((
        "On the map, drag the little house to move it and the dot to turn it.",
        "En el mapa, la casita lo mueve y el punto lo gira.",
    )));
}

/// Lista para elegir un tanque.
fn pick_model(ui: &mut Ui, id: &str, model: &mut Model) {
    ComboBox::from_id_salt(id).width(150.0).selected_text(&model.sheet().name).show_ui(ui, |ui| {
        for other in Model::ALL {
            ui.selectable_value(model, other, &other.sheet().name);
        }
    });
}

/// Lista para elegir qué tan buena es una tripulación. Sin nivel, es que hay de varios. Devuelve el elegido.
fn pick_skill(ui: &mut Ui, id: &str, current: Option<Skill>, lang: Lang, hint: &str) -> Option<Skill> {
    let mut chosen = None;
    let text = lang.of(current.map_or(("Mixed", "Variadas"), Skill::label));
    let list = ComboBox::from_id_salt(id).width(150.0).selected_text(text).show_ui(ui, |ui| {
        for skill in Skill::ALL {
            if ui.selectable_label(current == Some(skill), lang.of(skill.label())).on_hover_text(lang.of(about(skill))).clicked()
            {
                chosen = Some(skill);
            }
        }
    });
    list.response.on_hover_text(hint);
    chosen
}

/// Qué se puede esperar de cada nivel.
fn about(skill: Skill) -> Pair {
    match skill {
        Skill::NoThreat => ("Never fires or reacts: for trying things out", "Nunca tira ni reacciona: para probar con calma"),
        Skill::Rookie => ("Slow to notice, slow to aim, and misses a lot", "Tarda en ver, tarda en apuntar y yerra mucho"),
        Skill::Trained => ("Knows the basics; surprises confuse it", "Sabe lo básico; una sorpresa la confunde"),
        Skill::Regular => {
            ("Turns its front to you and warns the others by radio", "Te da el frente y avisa a las demás por radio")
        }
        Skill::Veteran => (
            "Corrects quickly, moves when shot at and comes looking for you",
            "Corrige rápido, se corre si le tirás y sale a buscarte",
        ),
        Skill::Elite => ("Sees you from afar and seldom misses", "Te ve de lejos y casi no yerra"),
    }
}

fn units_section(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
    title(ui, lang.of(("TANKS", "TANQUES")));
    Grid::new("modelos").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label(lang.of(("You drive", "Vos manejás")));
        let mut own = editor.map.player.model;
        pick_model(ui, "propio", &mut own);
        editor.map.player.change_model(own);
        ui.end_row();
        ui.label(lang.of(("New enemies", "Enemigos nuevos")));
        pick_model(ui, "nuevos", &mut editor.enemy);
        ui.end_row();
        ui.label(lang.of(("Enemy crews", "Tripulaciones")));
        let mut levels = editor.map.enemies.iter().filter(|unit| !unit.wrecked()).map(|unit| unit.skill);
        let first = levels.next().unwrap_or(editor.skill);
        let shared = levels.all(|level| level == first).then_some(first);
        let hint = lang.of((
            "How good they all are. Each one can be changed on its card",
            "Qué tan buenas son todas. En la ficha de cada tanque se cambia una sola",
        ));
        if let Some(skill) = pick_skill(ui, "tripulaciones", shared, lang, hint) {
            editor.skill = skill;
            editor.map.enemies.iter_mut().for_each(|unit| unit.skill = skill);
        }
        ui.end_row();
    });
    let rows: Vec<(Who, String, String, bool)> = editor
        .map
        .units()
        .map(|(who, unit)| {
            let state = match unit.motion {
                _ if unit.wrecked() => lang.of(("wreck", "carcasa")),
                Motion::Patrol(_) => lang.of(("moving", "móvil")),
                Motion::Fixed if who == Who::Player => "",
                Motion::Fixed => lang.of(("fixed", "fijo")),
            };
            let level = if who == Who::Player || unit.wrecked() { "" } else { lang.of(unit.skill.label()) };
            let state = [level, state].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(", ");
            (who, editor.name_of(who), format!("{state}  {}", square(unit.at.into())), unit.wrecked())
        })
        .collect();
    for (who, name, state, wrecked) in rows {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), eframe::egui::Sense::click());
        let fill = match (editor.selected == Some(who), response.hovered()) {
            (true, _) => Color32::from_rgb(36, 104, 134),
            (_, true) => Color32::from_rgb(56, 75, 92),
            _ => Color32::TRANSPARENT,
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, fill);
        let color = match who {
            _ if wrecked => theme::WRECK,
            Who::Player => theme::OWN,
            Who::Enemy(_) => theme::ENEMY,
        };
        painter.circle(rect.left_center() + vec2(11.0, 0.0), 5.0, color, (1.0, Color32::BLACK));
        let font = eframe::egui::FontId::proportional(13.0);
        painter.text(rect.left_center() + vec2(24.0, 0.0), Align2::LEFT_CENTER, name, font.clone(), theme::TEXT);
        painter.text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, state, font, DIM);
        let response = response.on_hover_text(lang.of((
            "Click to select it, double click to see it up close, right click for its card",
            "Clic para elegirlo, doble clic para verlo de cerca, clic derecho para su ficha",
        )));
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
        ui.weak(lang.of((
            "No enemies. Add them with the red tank on the left.",
            "Sin enemigos. Agregalos con el tanque rojo de la izquierda.",
        )));
    }
}

fn problems_section(editor: &mut Editor, ui: &mut Ui) {
    let lang = editor.lang;
    // Mientras se genera otro terreno, el que está a la vista es el anterior.
    let field = Arc::clone(&editor.field);
    let problems = editor.map.problems(&field.ground);
    if problems.is_empty() || editor.workshop.busy() {
        return;
    }
    title(ui, lang.of(("WORTH CHECKING", "PARA REVISAR")));
    for problem in problems {
        let text = match problem.who {
            Some(who) => format!("{}: {}", editor.name_of(who), lang.read(&problem.text)),
            None => {
                let mut letters = lang.read(&problem.text).chars();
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
    let lang = editor.lang;
    let Some((card, at, number)) = editor.card else { return };
    let heading = match card {
        Card::Unit(who) => editor.name_of(who),
        Card::Measure(_) => lang.of(("Measurement", "Medición")).into(),
        Card::Spot(at) => format!("{} {}", lang.of(("Square", "Cuadro")), square(at)),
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
    let lang = editor.lang;
    let ((east, north), (height, slope)) = (coordinates(at), probe(&editor.field, at));
    let up = lang.of(("m high", "m de altura"));
    ui.weak(format!("{east:04.0} E  {north:04.0} N · {height:.0} {up} · {slope:.0}°"));
    let wide = |text: &str| Button::new(text.to_string()).min_size(vec2(220.0, 24.0));
    for model in Model::ALL {
        let name = &model.sheet().short;
        if ui.add(wide(&lang.of((format!("Place an enemy {name} here"), format!("Poner un {name} enemigo acá"))))).clicked() {
            let who = editor.add(model, at);
            editor.selected = Some(who);
            editor.card = None;
        }
    }
    if ui.add(wide(lang.of(("Bring my tank here", "Traer mi tanque acá")))).clicked() {
        let who = editor.bring(at);
        editor.selected = Some(who);
        editor.card = None;
    }
}

fn measure_card(editor: &mut Editor, ui: &mut Ui, index: usize) {
    let lang = editor.lang;
    let Some(measure) = editor.measures.get_mut(index) else { return editor.card = None };
    ui.label(describe(measure, &editor.field, lang));
    if measure.round {
        let way = measure.to - measure.from;
        let mut radius = way.length();
        ui.horizontal(|ui| {
            ui.label(lang.of(("Radius", "Radio")));
            if ui.add(DragValue::new(&mut radius).range(1.0..=SIZE).suffix(" m").max_decimals(0)).changed() {
                let way = if way == Vec2::ZERO { vec2(1.0, 0.0) } else { way.normalized() };
                measure.to = measure.from + way * radius;
            }
        });
    }
    if ui.button(lang.of(("Delete", "Borrar"))).clicked() {
        editor.measures.remove(index);
        editor.card = None;
    }
}

fn unit_card(editor: &mut Editor, ui: &mut Ui, who: Who) {
    let lang = editor.lang;
    let prey = editor.map.player.model;
    let Some(unit) = editor.map.unit_mut(who) else { return editor.card = None };
    let own = who == Who::Player;
    ui.spacing_mut().slider_width = 130.0;
    Grid::new("datos").num_columns(2).spacing(vec2(12.0, 7.0)).show(ui, |ui| {
        ui.label(lang.of(("Tank", "Tanque")));
        let mut model = unit.model;
        pick_model(ui, "modelo", &mut model);
        unit.change_model(model);
        ui.end_row();
        ui.label(lang.of(("Position", "Posición")));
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
        ui.label(lang.of(("Heading", "Rumbo")));
        ui.horizontal(|ui| {
            let mut heading = unit.heading;
            if ui.add(DragValue::new(&mut heading).max_decimals(0).suffix("°")).changed() {
                unit.heading = heading.rem_euclid(360.0);
            }
            ui.weak(lang.of(("turret", "torreta")));
            ui.add(DragValue::new(&mut unit.turret).range(-180.0..=180.0).max_decimals(0).suffix("°")).on_hover_text(
                lang.of(("Relative to the hull. Positive, to the right", "Respecto del casco. Positivo, hacia la derecha")),
            );
        });
        ui.end_row();
        if !own {
            ui.label(lang.of(("State", "Estado")));
            ui.add_enabled_ui(!unit.wrecked(), |ui| {
                ui.horizontal(|ui| {
                    let moving = matches!(unit.motion, Motion::Patrol(_));
                    if ui.selectable_label(!moving, lang.of(("Fixed", "Fijo"))).clicked() {
                        unit.motion = Motion::Fixed;
                    }
                    if ui.selectable_label(moving, lang.of(("Moving", "Móvil"))).clicked() && !moving {
                        unit.motion = Motion::Patrol(60.0);
                    }
                });
            });
            ui.end_row();
            if let (false, Motion::Patrol(radius)) = (unit.wrecked(), &mut unit.motion) {
                ui.label(lang.of(("Area", "Zona")));
                ui.add(Slider::new(radius, 25.0..=400.0).step_by(5.0).suffix(" m"))
                    .on_hover_text(lang.of(("Radius of the circle it wanders in", "Radio del círculo que recorre al azar")));
                ui.end_row();
            }
        }
        if !own && !unit.wrecked() {
            ui.label(lang.of(("Crew", "Tripulación")));
            let hint = lang.of(about(unit.skill));
            if let Some(skill) = pick_skill(ui, "tripulación", Some(unit.skill), lang, hint) {
                unit.skill = skill;
            }
            ui.end_row();
        }
        ui.label(lang.of(("Initial damage", "Daño inicial")));
        let most = if own { 90.0 } else { 100.0 };
        ui.add(Slider::new(&mut unit.damage, 0.0..=most).step_by(5.0).fixed_decimals(0).suffix(lang.of(("%", " %"))));
        ui.end_row();
    });
    if unit.wrecked() {
        ui.weak(
            lang.of((
                "At 100% it is a burnt-out wreck: good for cover.",
                "Con 100 % es una carcasa quemada: sirve de cobertura.",
            )),
        );
    } else if !own {
        let name = &prey.sheet().short;
        if unit.skill.crew().is_none() {
            ui.weak(lang.of((
                "It never fires, even if you hit it. If it is moving, it keeps patrolling.",
                "Nunca dispara, aunque le pegues. Si es móvil, sigue paseando.",
            )));
        } else if let Some(crew) = unit.skill.crew().filter(|_| unit.shells() > 0) {
            let (sight, delay) = ((crew.spots(prey) / 10.0).round() * 10.0, crew.reaction + crew.aim);
            ui.weak(lang.of((
                format!("Spots your {name} at {sight:.0} m if it stands still in the open, and fires about {delay:.0} s later."),
                format!("Descubre a tu {name} a {sight:.0} m si está quieto y a la vista, y tira unos {delay:.0} s después."),
            )));
        }
        ui.add(Checkbox::new(&mut unit.objective, lang.of(("Must be destroyed to win", "Hay que destruirlo para ganar"))));
    }
    if !unit.wrecked() {
        ammunition(ui, unit, own, lang);
    }
    if !own {
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(lang.of(("Duplicate", "Duplicar"))).clicked() {
                editor.duplicate(who);
            }
            if ui.button(lang.of(("Delete", "Borrar"))).clicked() {
                editor.remove(who);
            }
        });
    }
}

fn ammunition(ui: &mut Ui, unit: &mut Unit, own: bool, lang: Lang) {
    for stowage in &unit.model.sheet().stowage {
        let total: u32 = stowage.loads.iter().map(|load| unit.rounds(&load.name)).sum();
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(lang.read(&stowage.weapon)).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak(format!("{total} {} {}", lang.of(("of", "de")), stowage.capacity))
            });
        });
        for load in &stowage.loads {
            ui.horizontal(|ui| {
                ui.label(&load.name);
                ui.weak(lang.read(&load.about));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let step = stowage.step;
                    let count = unit.rounds(&load.name);
                    // Se cambia de a cargadores enteros; no pasa de lo que entra en el tanque.
                    let more = ui.add_enabled(total + step <= stowage.capacity, Button::new("+").min_size(vec2(22.0, 0.0)));
                    if more
                        .on_disabled_hover_text(lang.of((
                            "No more room: first remove some other ammunition",
                            "No entra más: primero sacá de otra munición",
                        )))
                        .clicked()
                    {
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
        if ui.add_enabled(!unit.ammo.is_empty(), Button::new(lang.of(("Normal load", "Dotación normal"))).small()).clicked() {
            unit.ammo.clear();
        }
        if ui.add(Button::new(lang.of(("Empty all", "Vaciar todo"))).small()).clicked() {
            for stowage in &unit.model.sheet().stowage {
                for load in &stowage.loads {
                    unit.set_rounds(stowage, &load.name, 0);
                }
            }
        }
    });
    if !own {
        ui.weak(lang.of(("Without cannon rounds it does not shoot, nor explode.", "Sin tiros de cañón no dispara ni explota.")));
    }
}

pub fn dialogs(editor: &mut Editor, ctx: &Context) {
    let lang = editor.lang;
    notice(editor, ctx);
    if editor.help {
        help(editor, ctx);
    }
    crate::start::show(editor, ctx);
    let Some(request) = editor.asking.clone() else { return };
    let mut answer = None;
    let modal = Modal::new(Id::unique("sin guardar")).show(ctx, |ui| {
        ui.set_width(330.0);
        ui.label(RichText::new(lang.of(("There are unsaved changes", "Hay cambios sin guardar"))).strong().size(15.0));
        let name = &editor.map.name;
        ui.label(lang.of((format!("Save “{name}” before going on?"), format!("¿Guardar «{name}» antes de seguir?"))));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (text, choice) in [
                (lang.of(("Save", "Guardar")), 0),
                (lang.of(("Do not save", "No guardar")), 1),
                (lang.of(("Cancel", "Cancelar")), 2),
            ] {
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
    let lang = editor.lang;
    let modal = Modal::new(Id::unique("ayuda")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(RichText::new(lang.of(("How to use it", "Cómo se usa"))).strong().size(16.0).color(ACCENT));
        Grid::new("ayuda").num_columns(2).spacing(vec2(18.0, 7.0)).show(ui, |ui| {
            for (what, how) in [
                (lang.of(("Zoom in and out", "Acercar y alejar")), lang.of(("Mouse wheel, + and −; on the trackpad, pinch or\nswipe three fingers up or down", "Rueda del mouse, + y −; en el pad, pellizcar o deslizar\ntres dedos hacia arriba o abajo"))),
                (
                    lang.of(("Pan the map", "Correr el mapa")),
                    lang.of(("Drag the background, two fingers on the trackpad, or the arrows.\nWith another tool: space and drag", "Arrastrar el fondo, dos dedos en el pad, o las flechas.\nCon otra herramienta: espacio y arrastrar")),
                ),
                (lang.of(("Move a tank", "Mover un tanque")), lang.of(("Drag it", "Arrastrarlo"))),
                (lang.of(("Turn a tank", "Girar un tanque")), lang.of(("Select it and drag the light blue dot in front of it", "Elegirlo y arrastrar el punto celeste que tiene adelante"))),
                (lang.of(("A tank's card", "Ficha de un tanque")), lang.of(("Right click: crew, state, damage, ammunition", "Clic derecho: tripulación, estado, daño, munición"))),
                (lang.of(("Add something at a spot", "Agregar algo en un lugar")), lang.of(("Right click on the terrain", "Clic derecho sobre el terreno"))),
                (
                    lang.of(("Measure", "Medir")),
                    lang.of(("Drag from one point to the other, or click on each.\nStarting on a tank measures from its center", "Arrastrar de un punto al otro, o un clic en cada uno.\nSi se empieza sobre un tanque, mide desde su centro")),
                ),
                (lang.of(("Fix or delete a measurement", "Corregir o borrar una medición")), lang.of(("Drag its end; right click to delete it", "Arrastrar su punta; clic derecho para borrarla"))),
                (lang.of(("Tools", "Herramientas")), lang.of(("V select · P my tank · E enemies · R distance · C radius", "V elegir · P mi tanque · E enemigos · R distancia · C radio"))),
                (
                    lang.of(("Move or turn the town", "Mover o girar el pueblo")),
                    lang.of(("Drag the little house, or the dot at its edge.\nIt is added from the panel on the right", "Arrastrar la casita, o el punto del borde.\nSe agrega desde el panel de la derecha")),
                ),
                (lang.of(("New terrain", "Terreno nuevo")), "G"),
                (lang.of(("See the whole map", "Ver el mapa entero")), "F"),
                (lang.of(("Stop what you were doing", "Dejar lo que se estaba haciendo")), "Esc"),
            ] {
                ui.label(RichText::new(what).strong());
                ui.label(how);
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.weak(lang.of(("Maps are saved in the “maps” folder. To play one from the terminal: --map and its name.", "Los mapas se guardan en la carpeta «maps». Para jugar uno desde la terminal: --map y su nombre.")));
        ui.vertical_centered(|ui| ui.button(lang.of(("Close", "Cerrar"))).clicked()).inner
    });
    if modal.inner || modal.should_close() {
        editor.help = false;
    }
}
