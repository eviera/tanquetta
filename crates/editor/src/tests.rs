//! El editor entero, sin ventana, manejado con un mouse simulado.

use common::Lang;
use eframe::egui::{
    Context, CursorGrab, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, TouchPhase, Vec2,
    ViewportCommand, pos2, vec2,
};
use map::{Climate, Ground, Map, Model, Motion, SIZE, Skill, Who};

use crate::{
    canvas::{handle, label_place, town_handles},
    editor::{Card, Editor, Measure, Request, Tool, file_name},
    start::Setting,
    theme,
    view::{View, bearing, coordinates, square},
};

struct Bench {
    ctx: Context,
    editor: Editor,
    time: f64,
    /// Las veces que se fijó y se soltó la flecha.
    grabs: Vec<CursorGrab>,
}

impl Bench {
    fn new() -> Self {
        let ctx = Context::default();
        theme::apply(&ctx);
        let mut map = Map::demo();
        // Un solo enemigo, bien lejos, para que nada se superponga.
        map.enemies.truncate(1);
        (map.player.at, map.enemies[0].at) = ((0.0, 0.0), (400.0, -400.0));
        let editor = Editor::new(&ctx, map, None);
        let mut bench = Self { ctx, editor, time: 0.0, grabs: Vec::new() };
        bench.frame(vec![]);
        bench.frame(vec![]);
        bench
    }

    fn frame(&mut self, events: Vec<Event>) {
        // Los cuadros van espaciados: dos clics de una prueba no cuentan como doble clic.
        self.time += 0.2;
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0)));
        let input = RawInput { screen_rect, time: Some(self.time), max_texture_side: Some(4096), events, ..Default::default() };
        let editor = &mut self.editor;
        let output = self.ctx.run_ui(input, |ui| editor.ui(ui));
        for command in output.viewport_output.values().flat_map(|viewport| &viewport.commands) {
            if let ViewportCommand::CursorGrab(grab) = command {
                self.grabs.push(*grab);
            }
        }
        output.drop_without_applying_deltas();
    }

    fn at(&self, x: f32, z: f32) -> Pos2 {
        self.editor.view.to_screen(vec2(x, z))
    }

    fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
        self.frame(vec![Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }]);
    }

    fn click(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.button(pos, button, true);
        self.button(pos, button, false);
        self.frame(vec![]);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, PointerButton::Primary, true);
        for i in 1..=4 {
            self.frame(vec![Event::PointerMoved(from + (to - from) * i as f32 / 4.0)]);
        }
        self.button(to, PointerButton::Primary, false);
        self.frame(vec![]);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
    }
}

#[test]
fn enemies_are_placed_facing_the_player_or_the_drag() {
    let mut bench = Bench::new();
    bench.key(Key::E, Modifiers::NONE);
    assert_eq!(bench.editor.tool, Tool::Enemy);
    let spot = bench.at(-500.0, 0.0);
    bench.click(spot, PointerButton::Primary);
    let unit = &bench.editor.map.enemies[1];
    assert!((Vec2::from(unit.at) - vec2(-500.0, 0.0)).length() < 2.0, "quedó en {:?}", unit.at);
    assert!((unit.heading - 90.0).abs() < 1.0, "mira al este, hacia el jugador: {}", unit.heading);

    // Arrastrando hacia el sur, mira al sur.
    let (from, to) = (bench.at(-500.0, 300.0), bench.at(-500.0, 500.0));
    bench.drag(from, to);
    assert_eq!(bench.editor.map.enemies.len(), 3);
    assert!((bench.editor.map.enemies[2].heading - 180.0).abs() < 1.0);

    bench.key(Key::Escape, Modifiers::NONE);
    assert_eq!(bench.editor.tool, Tool::Select);
}

/// Con el mismo tanque de los dos lados no se confunden, y los enemigos nuevos son del modelo elegido.
#[test]
fn the_player_and_the_enemies_can_be_any_tank() {
    let mut bench = Bench::new();
    bench.editor.map.player.change_model(Model::Sherman);
    bench.key(Key::E, Modifiers::NONE);
    let spot = bench.at(-500.0, 0.0);
    bench.click(spot, PointerButton::Primary);
    bench.editor.enemy = Model::PanzerII;
    let spot = bench.at(-500.0, 300.0);
    bench.click(spot, PointerButton::Primary);
    let models: Vec<Model> = bench.editor.map.enemies.iter().map(|unit| unit.model).collect();
    assert_eq!(models, [Model::Sherman, Model::Sherman, Model::PanzerII]);
    assert_eq!(bench.editor.map.player.at, (0.0, 0.0), "el jugador no se movió");
    assert_eq!(bench.editor.name_of(Who::Player), "Sherman (you)");
    bench.key(Key::P, Modifiers::NONE);
    let spot = bench.at(100.0, 100.0);
    bench.click(spot, PointerButton::Primary);
    assert_eq!(bench.editor.map.enemies.len(), 3);
    assert!((Vec2::from(bench.editor.map.player.at) - vec2(100.0, 100.0)).length() < 2.0);
}

/// El nivel elegido para todos vale también para los que se agregan después, y cada uno puede tener el suyo.
#[test]
fn crews_have_a_level() {
    let mut bench = Bench::new();
    bench.editor.skill = Skill::Elite;
    bench.key(Key::E, Modifiers::NONE);
    let spot = bench.at(-500.0, 0.0);
    bench.click(spot, PointerButton::Primary);
    let skills: Vec<Skill> = bench.editor.map.enemies.iter().map(|unit| unit.skill).collect();
    assert_eq!(skills, [Skill::Rookie, Skill::Elite]);
    // La ficha se dibuja con cualquier nivel, y el mapa muestra hasta dónde ve.
    for skill in Skill::ALL {
        bench.editor.map.enemies[1].skill = skill;
        bench.editor.selected = Some(Who::Enemy(1));
        let enemy = bench.at(-500.0, 0.0);
        bench.click(enemy, PointerButton::Secondary);
        assert!(matches!(bench.editor.card, Some((Card::Unit(Who::Enemy(1)), ..))));
    }
}

#[test]
fn tanks_move_and_turn_and_each_drag_is_one_undo() {
    let mut bench = Bench::new();
    let original = bench.editor.map.clone();
    let (from, to) = (bench.at(400.0, -400.0), bench.at(300.0, 200.0));
    bench.drag(from, to);
    assert!((Vec2::from(bench.editor.map.enemies[0].at) - vec2(300.0, 200.0)).length() < 2.0);
    assert!(bench.editor.changed());

    // La manija está por delante del tanque; se la lleva hacia el este.
    let unit = &bench.editor.map.enemies[0];
    let center = bench.editor.view.to_screen(unit.at.into());
    let handle = center + crate::view::direction(unit.heading) * (12.0 + 24.0);
    bench.drag(handle, center + vec2(80.0, 0.0));
    assert!((bench.editor.map.enemies[0].heading - 90.0).abs() < 1.0);

    bench.key(Key::Z, Modifiers::COMMAND);
    bench.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(bench.editor.map, original);
    assert!(!bench.editor.can_undo() && !bench.editor.changed());
    bench.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!((Vec2::from(bench.editor.map.enemies[0].at) - vec2(300.0, 200.0)).length() < 2.0);
}

#[test]
fn right_click_opens_the_right_card() {
    let mut bench = Bench::new();
    let enemy = bench.at(400.0, -400.0);
    bench.click(enemy, PointerButton::Secondary);
    assert!(matches!(bench.editor.card, Some((Card::Unit(Who::Enemy(0)), ..))));
    // Con todos los estados posibles la ficha se dibuja sin problemas.
    bench.editor.map.enemies[0].motion = Motion::Patrol(80.0);
    bench.frame(vec![]);
    bench.editor.map.enemies[0].damage = 100.0;
    bench.frame(vec![]);

    let own = bench.at(0.0, 0.0);
    bench.click(own, PointerButton::Secondary);
    assert!(matches!(bench.editor.card, Some((Card::Unit(Who::Player), ..))));
    let empty = bench.at(-600.0, -600.0);
    bench.click(empty, PointerButton::Secondary);
    assert!(matches!(bench.editor.card, Some((Card::Spot(_), ..))));
    // Un clic afuera la cierra.
    let elsewhere = bench.at(-600.0, 700.0);
    bench.click(elsewhere, PointerButton::Primary);
    assert_eq!(bench.editor.card, None);
}

#[test]
fn measures_snap_to_tanks_by_drag_or_by_two_clicks() {
    let mut bench = Bench::new();
    bench.key(Key::R, Modifiers::NONE);
    let (own, enemy) = (bench.at(0.0, 0.0) + vec2(4.0, 3.0), bench.at(400.0, -400.0) + vec2(-3.0, 4.0));
    bench.drag(own, enemy);
    let measure = bench.editor.measures[0];
    assert_eq!((measure.from, measure.to), (Vec2::ZERO, vec2(400.0, -400.0)));
    assert!(!bench.editor.changed(), "medir no cambia el mapa");

    bench.key(Key::C, Modifiers::NONE);
    let (center, edge) = (bench.at(-500.0, 500.0), bench.at(-300.0, 500.0));
    bench.click(center, PointerButton::Primary);
    bench.click(edge, PointerButton::Primary);
    assert_eq!(bench.editor.measures.len(), 2);
    let ring = bench.editor.measures[1];
    assert!(ring.round && ((ring.to - ring.from).length() - 200.0).abs() < 3.0);

    // Esc a mitad de camino descarta la que se estaba haciendo.
    bench.click(center, PointerButton::Primary);
    bench.key(Key::Escape, Modifiers::NONE);
    assert_eq!(bench.editor.measures.len(), 2);
}

#[test]
fn wheel_zooms_and_two_fingers_pan() {
    let mut bench = Bench::new();
    let pointer = bench.at(200.0, 100.0);
    bench.frame(vec![Event::PointerMoved(pointer)]);
    let wheel = |unit, delta| Event::MouseWheel {
        unit,
        delta,
        phase: TouchPhase::Move,
        source: eframe::egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    };
    let scale = bench.editor.view.scale;
    for _ in 0..4 {
        bench.frame(vec![wheel(MouseWheelUnit::Line, vec2(0.0, 1.0))]);
    }
    assert!(bench.editor.view.scale > 1.5 * scale);
    let under = bench.editor.view.to_world(pointer);
    assert!((under - vec2(200.0, 100.0)).length() < 1.0, "lo que está bajo el puntero no se corre: {under:?}");

    let (scale, center) = (bench.editor.view.scale, bench.editor.view.center);
    bench.frame(vec![wheel(MouseWheelUnit::Point, vec2(-30.0, 0.0))]);
    assert_eq!(bench.editor.view.scale, scale);
    assert!(bench.editor.view.center.x > center.x);
    bench.frame(vec![Event::Zoom(1.3)]);
    assert!(bench.editor.view.scale > 1.2 * scale);
}

#[test]
fn new_terrain_keeps_the_tanks_and_reaches_the_screen() {
    let mut bench = Bench::new();
    let before = bench.editor.map.clone();
    bench.key(Key::G, Modifiers::NONE);
    assert_ne!(bench.editor.map.land, before.land);
    assert_eq!((&bench.editor.map.player, &bench.editor.map.enemies), (&before.player, &before.enemies));
    let field = bench.editor.workshop.wait().expect("se generó");
    assert_eq!(field.land, bench.editor.map.land);
    bench.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(bench.editor.map, before);
}

#[test]
fn saving_and_opening_gives_back_the_same_map() {
    let mut bench = Bench::new();
    let folder = std::env::temp_dir().join(format!("tanquetta-editor-{}", std::process::id()));
    let path = folder.join("prueba.ron");
    bench.key(Key::G, Modifiers::NONE);
    bench.editor.map.enemies[0].motion = Motion::Patrol(120.0);
    bench.editor.map.enemies[0].damage = 35.0;
    let ctx = bench.ctx.clone();
    assert!(bench.editor.save_to(&ctx, &path));
    assert!(!bench.editor.changed());
    let saved = bench.editor.map.clone();
    assert!(map::minimap::fresh(&path, &saved.land), "no guardó el minimapa");

    // Con cambios pregunta; sin guardar, abre igual lo pedido.
    bench.editor.map.enemies.clear();
    bench.editor.request(&ctx, Request::OpenFile(path.clone()));
    assert_eq!(bench.editor.asking, Some(Request::OpenFile(path.clone())));
    bench.frame(vec![]);
    bench.editor.fulfil(&ctx, Request::OpenFile(path.clone()));
    assert_eq!(bench.editor.map, saved);
    assert!(bench.editor.asking.is_none() && !bench.editor.can_undo());

    // ⌘Q con cambios también pregunta, en vez de cerrar.
    bench.editor.map.player.damage = 10.0;
    bench.key(Key::Q, Modifiers::COMMAND);
    assert_eq!(bench.editor.asking, Some(Request::Quit));
    (bench.editor.asking, bench.editor.map) = (None, saved.clone());

    // Un archivo roto avisa y no toca lo que está abierto.
    std::fs::write(&path, "esto no es un mapa").unwrap();
    bench.editor.fulfil(&ctx, Request::OpenFile(path));
    assert!(bench.editor.notice.as_ref().is_some_and(|notice| notice.error));
    assert_eq!(bench.editor.map, saved);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn deleting_and_duplicating() {
    let mut bench = Bench::new();
    let enemy = bench.at(400.0, -400.0);
    bench.click(enemy, PointerButton::Primary);
    bench.key(Key::D, Modifiers::COMMAND);
    assert_eq!(bench.editor.map.enemies.len(), 2);
    bench.key(Key::Delete, Modifiers::NONE);
    assert_eq!(bench.editor.map.enemies.len(), 1);
    // El propio no se puede borrar.
    bench.editor.selected = Some(Who::Player);
    bench.key(Key::Delete, Modifiers::NONE);
    assert_eq!(bench.editor.map.units().count(), 2);
}

#[test]
fn squares_and_coordinates() {
    assert_eq!(square(vec2(-SIZE / 2.0 + 1.0, -SIZE / 2.0 + 1.0)), "A1");
    assert_eq!(square(vec2(SIZE / 2.0 - 1.0, SIZE / 2.0 - 1.0)), "T20");
    assert_eq!(coordinates(vec2(-SIZE / 2.0, SIZE / 2.0)), (0.0, 0.0));
    assert_eq!(bearing(Vec2::ZERO, vec2(0.0, -10.0)), 0.0);
    assert_eq!(bearing(Vec2::ZERO, vec2(10.0, 0.0)), 90.0);
    let mut view = View::new();
    view.rect = Rect::from_min_size(pos2(50.0, 40.0), vec2(800.0, 700.0));
    view.fit();
    let there = view.to_world(view.to_screen(vec2(123.0, -456.0)));
    assert!((there - vec2(123.0, -456.0)).length() < 0.01);
    assert_eq!(file_name("Paso de Kasserine, año 43"), "paso-de-kasserine-ano-43");
    assert_eq!(file_name("¿?"), "map");
}

/// Cada lugar deja el mapa listo para jugar, y el jugador del pueblo aparece en una carretera, mirando hacia las casas.
#[test]
fn a_new_map_starts_somewhere() {
    let mut bench = Bench::new();
    let ctx = bench.ctx.clone();
    for (key, setting) in [Key::Num1, Key::Num2, Key::Num3].into_iter().zip(Setting::ALL) {
        for _ in 0..3 {
            bench.key(Key::N, Modifiers::COMMAND);
            bench.key(key, Modifiers::NONE);
            assert!(!bench.editor.starting && !bench.editor.changed(), "un mapa recién creado no tiene nada que guardar");
            let map = &bench.editor.map;
            assert_eq!(map.land.climate == Climate::Countryside, setting != Setting::Desert);
            assert_eq!((map.land.town.is_some(), map.sky.climate), (setting == Setting::Town, map.land.climate));
            let ground = Ground::new(&map.land);
            // Lo único que falta es a quién enfrentar.
            assert!(map.problems(&ground).iter().all(|problem| problem.who.is_none()));
            if let Some(town) = ground.town() {
                let at = map.player.position();
                let road = ground.shape().roads().distance(at).unwrap();
                assert!(road < -4.0 && !town.inside(at, 60.0), "{at} está a {road} m de la carretera");
                let turn =
                    (bearing(vec2(at.x, at.y), town.town.at.into()) - map.player.heading + 180.0).rem_euclid(360.0) - 180.0;
                assert!(turn.abs() < 75.0, "mira para otro lado: {turn}°");
            }
        }
    }

    // Con cambios sin guardar pregunta recién al elegir. Si se cancela, no se pierde nada.
    bench.editor.map.name = "Con cambios".into();
    let before = bench.editor.map.clone();
    bench.key(Key::N, Modifiers::COMMAND);
    bench.key(Key::Escape, Modifiers::NONE);
    assert!(!bench.editor.starting && bench.editor.asking.is_none() && bench.editor.map == before);
    bench.key(Key::N, Modifiers::COMMAND);
    bench.key(Key::Num2, Modifiers::NONE);
    assert_eq!(bench.editor.asking, Some(Request::New(Setting::Town)));
    assert!(bench.editor.map == before);
    bench.editor.fulfil(&ctx, Request::New(Setting::Town));
    bench.frame(vec![]);
    assert!(!bench.editor.starting && bench.editor.map.land.town.is_some());
}

/// Todo se dibuja en los dos idiomas, y el elegido llega a los nombres y a los avisos.
#[test]
fn the_language_changes_on_the_spot() {
    let mut bench = Bench::new();
    let ctx = bench.ctx.clone();
    let file = std::env::temp_dir().join(format!("tanquetta-editor-idioma-{}.txt", std::process::id()));
    bench.editor.lang_file = Some(file.clone());
    assert_eq!((bench.editor.lang, bench.editor.name_of(Who::Player)), (Lang::English, "Panzer II (you)".into()));
    bench.editor.speak(&ctx, Lang::Spanish);
    assert_eq!(bench.editor.name_of(Who::Player), "Panzer II (vos)");
    assert_eq!(common::prefs::read(Some(&file)).as_deref(), Some("es"));
    std::fs::remove_file(file).unwrap();
    for lang in Lang::ALL {
        bench.editor.lang = lang;
        bench.key(Key::N, Modifiers::COMMAND);
        assert!(bench.editor.starting);
        bench.editor.fulfil(&ctx, Request::New(Setting::Desert));
        assert_eq!(bench.editor.map.name, lang.of(map::UNTITLED));
        let at = bench.at(0.0, 0.0);
        bench.editor.open_card(Card::Unit(Who::Player), at);
        bench.editor.help = true;
        bench.frame(vec![]);
        bench.editor.help = false;
    }
}

/// Desliza tres dedos, con el arrastre de mouse que macOS agrega si está activado «arrastrar con tres dedos».
fn swipe(bench: &mut Bench, from: Pos2, climb: f32, dragging: bool) {
    bench.frame(vec![Event::PointerMoved(from)]);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let mut to = from;
    for i in 0..=5 {
        let height = 0.5 + climb * i as f32 / 5.0;
        bench.editor.trackpad.touch(&[height - 0.1, height, height + 0.1]);
        to = from - vec2(0.0, 200.0 * climb * i as f32 / 5.0);
        let mut events = vec![];
        if dragging {
            events.push(Event::PointerMoved(to));
            if i == 1 {
                events.push(button(from, true));
            }
        }
        bench.frame(events);
    }
    // Los dedos se levantan antes de que termine el arrastre, y la flecha queda libre enseguida.
    assert_eq!(std::mem::take(&mut bench.grabs), [CursorGrab::Locked]);
    bench.editor.trackpad.touch(&[]);
    bench.frame(vec![]);
    assert_eq!(std::mem::take(&mut bench.grabs), [CursorGrab::None]);
    if dragging {
        bench.frame(vec![button(to, false)]);
    }
    bench.frame(vec![]);
}

#[test]
fn three_fingers_zoom_with_any_tool() {
    for dragging in [false, true] {
        for tool in [Tool::Select, Tool::Enemy, Tool::Ruler] {
            let mut bench = Bench::new();
            (bench.editor.tool, bench.editor.selected) = (tool, Some(Who::Player));
            let (map, scale) = (bench.editor.map.clone(), bench.editor.view.scale);
            let from = bench.at(-300.0, 200.0);
            swipe(&mut bench, from, 0.4, dragging);
            assert!((bench.editor.view.scale / scale - 0.88f32.exp()).abs() < 0.01, "hacia arriba acerca");
            assert!((bench.editor.view.to_world(from) - vec2(-300.0, 200.0)).length() < 1.0, "el lugar señalado no se corre");
            swipe(&mut bench, from, -0.4, dragging);
            assert!((bench.editor.view.scale / scale - 1.0).abs() < 0.01, "hacia abajo aleja");
            assert_eq!((&bench.editor.map, bench.editor.measures.len(), bench.editor.selected), (&map, 0, Some(Who::Player)));
            // Después, la herramienta anda como siempre.
            bench.click(from, PointerButton::Primary);
            assert_eq!(bench.editor.map.enemies.len(), if tool == Tool::Enemy { 2 } else { 1 });
        }
    }
}

/// Ni el tanque, ni su punto de girar, ni la punta de una medición se mueven.
#[test]
fn three_fingers_zoom_over_anything() {
    let mut bench = Bench::new();
    bench.editor.selected = Some(Who::Player);
    bench.editor.measures.push(Measure { from: vec2(-300.0, 0.0), to: vec2(-300.0, 300.0), round: false });
    let (map, measures) = (bench.editor.map.clone(), bench.editor.measures.clone());
    let turning = handle(&map.player, bench.editor.view);
    for from in [bench.at(0.0, 0.0), turning, bench.at(-300.0, 300.0), bench.at(400.0, -400.0)] {
        let scale = bench.editor.view.scale;
        swipe(&mut bench, from, 0.4, true);
        assert!(bench.editor.view.scale > 2.0 * scale);
        swipe(&mut bench, from, -0.4, true);
        assert_eq!((&bench.editor.map, &bench.editor.measures, bench.editor.selected), (&map, &measures, Some(Who::Player)));
    }
}

/// Cambiar el cielo se puede deshacer, se guarda con el mapa y no obliga a rehacer el terreno.
#[test]
fn the_sky_is_part_of_the_map() {
    let mut bench = Bench::new();
    let (before, land) = (bench.editor.map.sky, bench.editor.map.land.clone());
    bench.editor.map.sky = map::Sky { hour: 22.5, clouds: 60.0, moon: map::Moon::Full, ..Default::default() };
    bench.frame(vec![]);
    bench.frame(vec![]);
    assert!(bench.editor.changed() && bench.editor.can_undo() && bench.editor.map.land == land && !bench.editor.workshop.busy());
    bench.editor.undo();
    assert_eq!(bench.editor.map.sky, before);
    bench.editor.redo();
    assert_eq!(bench.editor.map.sky.hour, 22.5);
}

/// El cartel del alcance va arriba; si ahí no entra, se corre por la circunferencia hasta donde se vea.
#[test]
fn the_sight_label_stays_on_screen() {
    let visible = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 800.0));
    let center = pos2(500.0, 400.0);
    assert!(label_place(center, 200.0, visible).unwrap().distance(pos2(500.0, 200.0)) < 0.1);
    let moved = label_place(center, 390.0, visible).unwrap();
    assert!(visible.contains(moved) && (moved.distance(center) - 390.0).abs() < 0.1);
    // Con todo el mapa visible adentro del círculo, no hay dónde ponerlo.
    assert_eq!(label_place(center, 2000.0, visible), None);
}

/// El pueblo se pone desde el panel y se acomoda en el mapa con sus dos manijas; cada arrastre se deshace de una.
#[test]
fn the_town_is_moved_and_turned_on_the_map() {
    let mut bench = Bench::new();
    bench.editor.map.player.at = (-500.0, 500.0);
    bench.editor.toggle_town();
    bench.frame(vec![]);
    let town = |bench: &Bench| bench.editor.map.land.town.unwrap();
    let before = town(&bench);

    let [center, _] = town_handles(&before, bench.editor.view);
    let target = bench.at(150.0, -100.0);
    bench.drag(center, target);
    let moved = town(&bench);
    assert!((Vec2::from(moved.at) - vec2(150.0, -100.0)).length() < 3.0, "{:?}", moved.at);

    let [center, turn] = town_handles(&moved, bench.editor.view);
    bench.drag(turn, center + vec2((turn - center).length(), 0.0));
    assert_eq!(town(&bench).turn, 90.0);

    // Del borde no pasa: tiene que entrar entero.
    let [center, _] = town_handles(&town(&bench), bench.editor.view);
    let corner = bench.at(990.0, 990.0);
    bench.drag(center, corner);
    let edge = town(&bench).edge();
    assert_eq!(town(&bench).at, (edge, edge));

    let field = bench.editor.workshop.wait();
    assert!(field.is_none_or(|field| field.ground.town().is_some()));
    for _ in 0..3 {
        bench.editor.undo();
    }
    assert_eq!(town(&bench), before);
    bench.editor.undo();
    assert!(bench.editor.map.land.town.is_none());
}

/// Sin archivo, el minimapa no tiene dónde ir.
#[test]
fn the_minimap_is_rebuilt_next_to_the_map() {
    let mut bench = Bench::new();
    let ctx = bench.ctx.clone();
    bench.editor.rebuild_minimap(&ctx);
    assert!(bench.editor.notice.as_ref().is_some_and(|notice| notice.error));
    let folder = std::env::temp_dir().join(format!("tanquetta-editor-minimapa-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("prueba.ron");
    bench.editor.path = Some(path.clone());
    bench.editor.rebuild_minimap(&ctx);
    assert!(map::minimap::fresh(&path, &bench.editor.map.land));
    std::fs::remove_dir_all(folder).unwrap();
}
