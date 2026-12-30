//! Controles del jugador: teclado, mouse y control de Xbox. Toda la asignación de botones está en este archivo.

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

use crate::{
    binoculars::Binoculars,
    damage::Dying,
    menu::playing,
    mission::Mission,
    sight::Sight,
    vehicle::{Driver, Tank},
    weapons::Trigger,
    world::Restart,
};

/// El tanque que maneja el jugador.
#[derive(Component)]
pub struct Player;

/// Qué hacer con los binoculares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raise {
    Toggle,
    Up,
    Down,
}

/// Pedidos a la cámara en este cuadro.
#[derive(Resource, Default)]
pub struct CameraInput {
    /// Giro (positivo a la izquierda) y elevación (positivo hacia abajo), en radianes.
    pub look: Vec2,
    /// Afuera, devuelve la cámara a su lugar; por la mira y por los binoculares, cambia el aumento.
    pub recenter: bool,
    /// Entra o sale de la mira.
    pub sight: bool,
    pub binoculars: Option<Raise>,
    /// Lo mismo que `look`, a la velocidad que hace falta mirando por la mira.
    pub fine: Vec2,
    /// Puntos que se mueve el dial de distancia, y el aumento: la cruceta de costado y hacia arriba y abajo.
    pub range: i32,
    pub zoom: i32,
    /// La rueda, Z y X: mueven la distancia en las miras que la llevan, y en lo demás, el aumento.
    pub wheel: i32,
}

/// Pide enderezar el tanque si quedó volcado.
#[derive(Message)]
pub struct ResetTank;

/// Prende o apaga una ayuda de la pantalla.
#[derive(Message, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Switch {
    Map,
    Radar,
}

/// Llama al comandante para que diga lo que ve.
#[derive(Message)]
pub struct AskCommander;

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraInput>()
            .add_message::<ResetTank>()
            .add_message::<Restart>()
            .add_message::<Switch>()
            .add_message::<AskCommander>()
            .add_systems(
                PreUpdate,
                (drive, look, use_sight, use_binoculars, shoot, grab_cursor, ask_restart, switch, ask_commander)
                    .chain()
                    .after(bevy::input::InputSystems)
                    .run_if(playing),
            );
    }
}

const MOUSE_SENSITIVITY: f32 = 0.0025;
/// Radianes por segundo con el stick a fondo y con las teclas.
const STICK_SPEED: f32 = 2.6;
const KEY_SPEED: f32 = 1.6;
/// Velocidad de la mira hacia arriba y hacia abajo, respecto de la de los costados, con el stick y las teclas.
const VERTICAL: f32 = 0.4;

/// Por la mira todo se ve más cerca y la torreta va a manivela: el stick a fondo apenas supera su velocidad real.
const FINE_MOUSE: f32 = 0.0009;
const FINE_STICK: f32 = 0.28;
const FINE_KEY: f32 = 0.10;
/// Segundos hasta que se repite el dial al mantenerlo apretado, y entre repeticiones.
const DIAL_WAIT: f32 = 0.35;
const DIAL_REPEAT: f32 = 0.09;

fn axis(keys: &ButtonInput<KeyCode>, plus: KeyCode, minus: KeyCode) -> f32 {
    keys.pressed(plus) as i8 as f32 - keys.pressed(minus) as i8 as f32
}

/// Stick de la cámara y la torreta. Mover la mira hacia los costados es lo más común y el pulgar nunca va derecho: cuanto
/// más se empuja de costado, más desvío vertical se ignora. Y subir o bajar es más lento, para afinar la puntería.
pub fn look_stick(stick: Vec2) -> Vec2 {
    let ease = |value: f32, dead: f32| ((value.abs() - dead) / (1.0 - dead)).clamp(0.0, 1.0).powf(1.5) * value.signum();
    let side = ease(stick.x, 0.12 + 0.06 * stick.y.abs());
    let rise = ease(stick.y, 0.14 + 0.34 * stick.x.abs());
    Vec2::new(side, rise * VERTICAL)
}

/// Filtra el temblor del pulgar: los cambios chicos no mueven el pedido, así el tanque no acelera y frena sin motivo.
#[derive(Default)]
pub struct Thumb(Vec2);

impl Thumb {
    const PLAY: Vec2 = Vec2::new(0.03, 0.09);

    pub fn steady(&mut self, stick: Vec2) -> Vec2 {
        self.0 = self.0.clamp(stick - Self::PLAY, stick + Self::PLAY);
        // El centro y el fondo se respetan exactos.
        let settle = |held: f32, stick: f32, play: f32| if stick == 0.0 { 0.0 } else { (held / (1.0 - play)).clamp(-1.0, 1.0) };
        Vec2::new(settle(self.0.x, stick.x, Self::PLAY.x), settle(self.0.y, stick.y, Self::PLAY.y))
    }
}

/// Stick de manejo. El pulgar nunca empuja perfectamente derecho: cuanto más se empuja hacia un lado, más desvío del
/// otro se ignora. Así avanzar recto y girar en el lugar salen sin puntería.
pub fn drive_stick(stick: Vec2) -> Vec2 {
    // En diagonal el stick llega a 0,7 de cada lado: se estira para poder ir a fondo y doblar a fondo a la vez.
    let stick = stick * (stick.length() / stick.abs().max_element().max(1e-3));
    let ease = |value: f32, other: f32| {
        let dead = 0.11 + 0.08 * other.abs();
        ((value.abs() - dead) / (0.95 - dead)).clamp(0.0, 1.0) * value.signum()
    };
    let (x, y) = (ease(stick.x, stick.y), ease(stick.y, stick.x));
    // Más fino cerca del centro para dirigir.
    Vec2::new(x * x.abs().powf(0.2), y)
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn drive(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut thumb: Local<Thumb>,
    mut reset: MessageWriter<ResetTank>,
    mut player: Query<&mut Driver, (With<Player>, With<Tank>, Without<Dying>)>,
) {
    let mut throttle = axis(&keys, KeyCode::KeyW, KeyCode::KeyS);
    let mut steer = axis(&keys, KeyCode::KeyD, KeyCode::KeyA);
    let mut wants_reset = keys.just_pressed(KeyCode::Backspace);
    for gamepad in &gamepads {
        let stick = thumb.steady(drive_stick(gamepad.left_stick()));
        throttle += stick.y;
        steer += stick.x;
        wants_reset |= gamepad.just_pressed(GamepadButton::Select);
    }
    for mut driver in &mut player {
        *driver = Driver { throttle: throttle.clamp(-1.0, 1.0), steer: steer.clamp(-1.0, 1.0) };
    }
    if wants_reset {
        reset.write(ResetTank);
    }
}

fn look(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    gamepads: Query<&Gamepad>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    mut camera: ResMut<CameraInput>,
) {
    let dt = time.delta_secs();
    *camera = CameraInput::default();
    let arrows = Vec2::new(
        axis(&keys, KeyCode::ArrowLeft, KeyCode::ArrowRight),
        axis(&keys, KeyCode::ArrowDown, KeyCode::ArrowUp) * VERTICAL,
    );
    camera.look += arrows * KEY_SPEED * dt;
    camera.fine += arrows * FINE_KEY * dt;
    if cursor.iter().any(|cursor| cursor.grab_mode != CursorGrabMode::None) {
        let motion = Vec2::new(-motion.delta.x, motion.delta.y);
        camera.look += motion * MOUSE_SENSITIVITY;
        camera.fine += motion * FINE_MOUSE;
    }
    camera.recenter = keys.just_pressed(KeyCode::KeyC);
    for gamepad in &gamepads {
        let stick = look_stick(gamepad.right_stick());
        camera.look -= stick * STICK_SPEED * dt;
        camera.fine -= stick * FINE_STICK * dt;
        camera.recenter |= gamepad.just_pressed(GamepadButton::RightThumb);
    }
}

/// Un par de botones opuestos: un toque mueve un punto; mantenerlo, sigue.
#[derive(Default)]
struct Repeat(f32);

impl Repeat {
    fn ticks(&mut self, more: bool, less: bool, dt: f32) -> i32 {
        let way = more as i32 - less as i32;
        if way == 0 {
            self.0 = 0.0;
            return 0;
        }
        let first = self.0 == 0.0;
        self.0 += dt.max(1e-4);
        let again = self.0 > DIAL_WAIT + DIAL_REPEAT;
        if again {
            self.0 -= DIAL_REPEAT;
        }
        way * (first as i32 + again as i32)
    }
}

/// Botones de la mira: entrar, salir, la distancia y el aumento.
#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn use_sight(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    gamepads: Query<&Gamepad>,
    mut held: Local<[Repeat; 3]>,
    mut wheel: Local<f32>,
    mut camera: ResMut<CameraInput>,
) {
    let tapped = |button| gamepads.iter().any(|gamepad| gamepad.just_pressed(button));
    let pressed = |button| gamepads.iter().any(|gamepad| gamepad.pressed(button));
    camera.sight =
        tapped(GamepadButton::LeftTrigger2) || buttons.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::KeyQ);

    let dt = time.delta_secs();
    let [zoom, range, either] = &mut *held;
    camera.zoom = zoom.ticks(pressed(GamepadButton::DPadUp), pressed(GamepadButton::DPadDown), dt);
    camera.range = range.ticks(pressed(GamepadButton::DPadRight), pressed(GamepadButton::DPadLeft), dt);
    camera.wheel = either.ticks(keys.pressed(KeyCode::KeyX), keys.pressed(KeyCode::KeyZ), dt);
    *wheel += match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    camera.wheel += *wheel as i32;
    *wheel = wheel.fract();
}

/// B los pone y los saca. En el control se mira mientras se mantiene LB: ese botón deja libres los dos pulgares, para manejar y para mirar.
fn use_binoculars(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut held: Local<bool>,
    mut camera: ResMut<CameraInput>,
) {
    let pressed = gamepads.iter().any(|gamepad| gamepad.pressed(GamepadButton::LeftTrigger));
    let before = std::mem::replace(&mut *held, pressed);
    if pressed != before {
        camera.binoculars = Some(if pressed { Raise::Up } else { Raise::Down });
    }
    if keys.just_pressed(KeyCode::KeyB) {
        camera.binoculars = Some(Raise::Toggle);
    }
}

/// Segundos que hay que mantener la cruceta para prender o apagar algo.
const SWITCH_HOLD: f32 = 0.45;

/// Minimapa y radar: M y N, o mantener la cruceta hacia arriba o hacia abajo. Por la mira y por los
/// binoculares esas dos cambian el aumento; ahí ninguno de los dos se ve: si se la apretó mirando, no cuenta.
fn switch(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    sight: Option<Res<Sight>>,
    binoculars: Option<Res<Binoculars>>,
    mut held: Local<[f32; 2]>,
    mut switches: MessageWriter<Switch>,
) {
    let looking = sight.is_some_and(|sight| sight.active) || binoculars.is_some_and(|binoculars| binoculars.active);
    let ways = [(KeyCode::KeyM, GamepadButton::DPadUp, Switch::Map), (KeyCode::KeyN, GamepadButton::DPadDown, Switch::Radar)];
    for ((key, button, switch), held) in ways.into_iter().zip(held.iter_mut()) {
        let before = *held;
        *held = match gamepads.iter().any(|gamepad| gamepad.pressed(button)) {
            false => 0.0,
            // Ya no llega hasta que se suelte.
            true if looking => f32::INFINITY,
            true => before + time.delta_secs(),
        };
        if keys.just_pressed(key) || (before < SWITCH_HOLD && (SWITCH_HOLD..f32::INFINITY).contains(held)) {
            switches.write(switch);
        }
    }
}

/// T, o el botón A del control.
fn ask_commander(keys: Res<ButtonInput<KeyCode>>, gamepads: Query<&Gamepad>, mut asks: MessageWriter<AskCommander>) {
    if keys.just_pressed(KeyCode::KeyT) || gamepads.iter().any(|gamepad| gamepad.just_pressed(GamepadButton::South)) {
        asks.write(AskCommander);
    }
}

/// Segundos que hay que mantener el botón Menú para empezar de nuevo sin haber ganado.
pub const RESTART_HOLD: f32 = 1.0;

fn ask_restart(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mission: Option<Res<Mission>>,
    mut held: Local<f32>,
    mut restart: MessageWriter<Restart>,
) {
    let over = mission.is_some_and(|mission| mission.over());
    let pressed = gamepads.iter().any(|gamepad| gamepad.pressed(GamepadButton::Start));
    let before = *held;
    *held = if pressed { *held + time.delta_secs() } else { 0.0 };
    let tapped = gamepads.iter().any(|gamepad| gamepad.just_pressed(GamepadButton::Start)) || keys.just_pressed(KeyCode::Enter);
    let insisted = before < RESTART_HOLD && *held >= RESTART_HOLD;
    if keys.just_pressed(KeyCode::F5) || (over && tapped) || insisted {
        restart.write(Restart);
    }
}

pub fn shoot(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    gamepads: Query<&Gamepad>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    binoculars: Option<Res<Binoculars>>,
    mut armed: Local<bool>,
    mut player: Query<&mut Trigger, (With<Player>, Without<Dying>)>,
) {
    // El clic que captura el mouse no dispara.
    if buttons.just_pressed(MouseButton::Left) {
        *armed = cursor.iter().any(|cursor| cursor.grab_mode != CursorGrabMode::None);
    }
    let pressed = |button| gamepads.iter().any(|gamepad| gamepad.pressed(button));
    let tapped = |button| gamepads.iter().any(|gamepad| gamepad.just_pressed(button));
    // Con los binoculares puestos no se ve a dónde apunta el cañón: no se tira a ciegas.
    let looking = binoculars.is_some_and(|binoculars| binoculars.active);
    for mut trigger in &mut player {
        trigger.main = keys.pressed(KeyCode::Space)
            || (*armed && buttons.pressed(MouseButton::Left))
            || pressed(GamepadButton::RightTrigger2);
        trigger.main &= !looking;
        trigger.coaxial = keys.pressed(KeyCode::KeyF) || pressed(GamepadButton::RightTrigger);
        trigger.coaxial &= !looking;
        for (round, key) in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4].into_iter().enumerate() {
            if keys.just_pressed(key) {
                trigger.select = Some(round);
            }
        }
        // Solo elige: se empieza a cargar cuando se queda en una.
        if tapped(GamepadButton::North) {
            trigger.cycle = 1;
        }
        trigger.reload |= keys.just_pressed(KeyCode::KeyR) || tapped(GamepadButton::West);
    }
}

/// El mouse queda capturado al hacer clic en la ventana. Lo libera la pausa.
fn grab_cursor(buttons: Res<ButtonInput<MouseButton>>, mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>) {
    for mut cursor in &mut cursor {
        if buttons.just_pressed(MouseButton::Left) && cursor.grab_mode == CursorGrabMode::None {
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use bevy::{
        input::{InputPlugin, gamepad::GamepadAxis},
        time::TimeUpdateStrategy,
    };

    use super::*;
    use crate::vehicle::spec::TankSpec;

    fn setup() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin, ControlsPlugin));
        let tank = app.world_mut().spawn((Player, Tank(Arc::new(TankSpec::panzer_ii())), Driver::default())).id();
        app.update();
        (app, tank)
    }

    #[test]
    fn wasd_drives() {
        let (mut app, tank) = setup();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::KeyA);
        app.update();
        let driver = app.world().get::<Driver>(tank).unwrap();
        assert_eq!((driver.throttle, driver.steer), (1.0, -1.0));
        assert_eq!(app.world().resource::<CameraInput>().look, Vec2::ZERO);
    }

    /// Las flechas giran la cámara a la izquierda y hacia arriba, sin mover el tanque.
    #[test]
    fn arrows_look() {
        let (mut app, tank) = setup();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ArrowLeft);
        keys.press(KeyCode::ArrowUp);
        app.update();
        let input = app.world().resource::<CameraInput>();
        assert!(input.look.x > 0.0 && input.look.y < 0.0);
        assert!(input.fine.x > 0.0 && input.fine.y < 0.0);
        let driver = app.world().get::<Driver>(tank).unwrap();
        assert_eq!((driver.throttle, driver.steer), (0.0, 0.0));
    }

    #[test]
    fn left_stick_drives() {
        let (mut app, tank) = setup();
        let mut gamepad = Gamepad::default();
        gamepad.analog_mut().set(GamepadAxis::LeftStickY, -1.0);
        app.world_mut().spawn(gamepad);
        app.update();
        let driver = app.world().get::<Driver>(tank).unwrap();
        assert_eq!((driver.throttle, driver.steer), (-1.0, 0.0));
    }

    #[test]
    fn triggers_and_buttons_work_the_guns() {
        let (mut app, tank) = setup();
        app.world_mut().entity_mut(tank).insert(Trigger::default());
        let mut gamepad = Gamepad::default();
        gamepad.digital_mut().press(GamepadButton::RightTrigger2);
        gamepad.digital_mut().press(GamepadButton::North);
        app.world_mut().spawn(gamepad);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyF);
        // Un cuadro entero borraría el «recién apretado» del control simulado.
        app.world_mut().run_system_cached(shoot).unwrap();
        let trigger = app.world().get::<Trigger>(tank).unwrap();
        assert!(trigger.main && trigger.coaxial && !trigger.reload);
        assert_eq!(trigger.cycle, 1);
    }

    /// Un toque de L2 pide la mira una sola vez, aunque se lo mantenga apretado. La cruceta: arriba el aumento y a la derecha la distancia.
    #[test]
    fn left_trigger_and_cross_work_the_sight() {
        let (mut app, _) = setup();
        let mut gamepad = Gamepad::default();
        gamepad.digital_mut().press(GamepadButton::LeftTrigger2);
        gamepad.digital_mut().press(GamepadButton::DPadUp);
        let gamepad = app.world_mut().spawn(gamepad).id();
        app.world_mut().run_system_cached(use_sight).unwrap();
        let input = app.world().resource::<CameraInput>();
        assert!(input.sight && (input.zoom, input.range, input.wheel) == (1, 0, 0));
        let mut buttons = app.world_mut().get_mut::<Gamepad>(gamepad).unwrap();
        buttons.digital_mut().reset_all();
        buttons.digital_mut().press(GamepadButton::DPadLeft);
        app.world_mut().run_system_cached(use_sight).unwrap();
        let input = app.world().resource::<CameraInput>();
        assert!(!input.sight && (input.zoom, input.range, input.wheel) == (0, -1, 0));
    }

    /// Los binoculares se miran mientras se mantiene LB, y no tocan la munición.
    #[test]
    fn the_left_bumper_holds_the_binoculars() {
        let (mut app, tank) = setup();
        app.world_mut().entity_mut(tank).insert(Trigger::default());
        let gamepad = app.world_mut().spawn(Gamepad::default()).id();
        let mut asked = Vec::new();
        for frame in 0..10 {
            let mut buttons = app.world_mut().get_mut::<Gamepad>(gamepad).unwrap();
            match frame {
                2 => buttons.digital_mut().press(GamepadButton::LeftTrigger),
                6 => buttons.digital_mut().release(GamepadButton::LeftTrigger),
                _ => {}
            }
            app.update();
            asked.extend(app.world().resource::<CameraInput>().binoculars.map(|raise| (frame, raise)));
        }
        assert_eq!(asked, [(2, Raise::Up), (6, Raise::Down)]);
        assert_eq!(app.world().get::<Trigger>(tank).unwrap().cycle, 0);
    }

    /// Hay que mantener la cruceta, y cada vez cambia una sola vez. Con el teclado alcanza un toque.
    #[test]
    fn holding_the_cross_switches_the_map_and_the_radar() {
        let (mut app, _) = setup();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(50)));
        let gamepad = app.world_mut().spawn(Gamepad::default()).id();
        let hold = |app: &mut App, button: GamepadButton, frames: usize| {
            app.world_mut().get_mut::<Gamepad>(gamepad).unwrap().digital_mut().press(button);
            let mut asked = Vec::new();
            for _ in 0..frames {
                app.update();
                asked.extend(app.world_mut().resource_mut::<Messages<Switch>>().drain());
            }
            app.world_mut().get_mut::<Gamepad>(gamepad).unwrap().digital_mut().release(button);
            app.update();
            asked
        };
        assert_eq!(hold(&mut app, GamepadButton::DPadUp, 4), []);
        assert_eq!(hold(&mut app, GamepadButton::DPadUp, 10), [Switch::Map]);
        assert_eq!(hold(&mut app, GamepadButton::DPadDown, 10), [Switch::Radar]);
        // Por la mira, la cruceta es del dial, aunque se salga con ella apretada.
        app.init_resource::<Sight>();
        app.world_mut().resource_mut::<Sight>().active = true;
        assert_eq!(hold(&mut app, GamepadButton::DPadUp, 12), []);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyN);
        app.world_mut().run_system_cached(switch).unwrap();
        assert_eq!(app.world_mut().resource_mut::<Messages<Switch>>().drain().collect::<Vec<_>>(), [Switch::Radar]);
    }

    #[test]
    fn sweeping_sideways_keeps_the_elevation() {
        // El pulgar barre de costado con hasta 20 grados de desvío.
        for degrees in [-20.0, -10.0, 10.0, 20.0f32] {
            let look = look_stick(Vec2::from_angle(degrees.to_radians()));
            assert_eq!(look.y.abs(), 0.0, "{degrees}°");
            assert!(look.x > 0.8);
        }
        let (side, up) = (look_stick(Vec2::X), look_stick(Vec2::Y));
        assert!(side.x == 1.0 && up.y == VERTICAL && up.x == 0.0);
        // En diagonal se mueve en los dos sentidos.
        let both = look_stick(Vec2::new(0.7, 0.7));
        assert!(both.x > 0.3 && both.y > 0.03);
    }

    #[test]
    fn a_shaky_thumb_still_goes_straight() {
        assert_eq!(drive_stick(Vec2::new(0.15, 0.95)).x, 0.0);
        assert_eq!(drive_stick(Vec2::new(0.95, -0.15)).y, 0.0);
        assert_eq!(drive_stick(Vec2::new(0.02, 0.05)), Vec2::ZERO);
        assert!(drive_stick(Vec2::new(0.5, 0.8)).x > 0.1);
    }
}
