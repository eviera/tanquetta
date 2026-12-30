//! Indicadores en pantalla: velocidad, marcha, puntería y ayuda de controles.

use avian3d::prelude::*;
use ballistics::Shot;
use bevy::prelude::*;

use crate::{
    binoculars::Eyepiece,
    camera::{CameraSet, Orbit, aim_direction},
    controls::Player,
    damage::Dying,
    lang::{Lang, Pair},
    menu::{Menu, playing},
    mission::Mission,
    vehicle::{Tank, Turret, VehicleState},
    weapons::{Armament, Weather, gun::Gun, muzzles, projectile::Scene},
};

#[derive(Component)]
struct Dashboard;
#[derive(Component)]
struct Help;
/// Recuadro de una munición, según su orden.
#[derive(Component)]
struct Slot(usize);
/// Parte iluminada del recuadro.
#[derive(Component)]
struct SlotReady(usize);
#[derive(Component)]
struct SlotCount(usize);
/// Fila de recuadros.
#[derive(Component)]
struct SlotRow;
/// A dónde se quiere apuntar.
#[derive(Component)]
struct Crosshair;
/// Dónde pegaría un tiro ahora.
#[derive(Component)]
struct GunMarker;

const HELP: Pair = (
    "CONTROLS (H to hide)
Forward, reverse, turn: W A S D / left stick
Brake: push back; hold it to reverse
Camera and turret: mouse or arrows / right stick
Fire the selected weapon: click or Space / RT     Reload: R / X
Select: 1, 2, 3, 4 / Y (it starts loading when you stop on one)
Machine gun, without selecting it: F / RB
Gunsight: right click or Q / LT (on and off)     Range (Panzer II, Tiger): wheel or Z / X, D-pad ← →     Zoom (Tiger, Abrams): C, D-pad ↑ ↓
Binoculars: B / hold LB     Zoom: wheel or Z / X, D-pad ↑ ↓     They look where the commander has just called
White dot: where you want to aim. Circle: where the shot will land
Camera back in place: C / press the right stick     Through the gunsight (Tiger, Abrams) or binoculars: zoom
Set upright if you roll over: Backspace / View button     Restart: F5 / hold Menu
Minimap: M / hold D-pad ↑     Radar: N / hold D-pad ↓     (on and off; not through the gunsight)
Ask the commander what he sees: T / A
Pause: Esc / tap Menu     Graphics level: G     Show collision shapes: F3",
    "CONTROLES (H para ocultar)
Avanzar, retroceder, girar: W A S D / stick izquierdo
Frenar: empujar hacia atrás; si seguís, retrocede
Cámara y torreta: mouse o flechas / stick derecho
Disparar lo elegido: clic o Espacio / RT     Recargar: R / X
Elegir: 1, 2, 3, 4 / Y (empieza a cargar cuando te quedás en una)
Ametralladora sin elegirla: F / RB
Mira: L2 o clic derecho o Q (entrar y salir)     Distancia (Panzer II, Tiger): rueda o Z / X, cruceta ← →     Aumento (Tiger, Abrams): C, cruceta ↑ ↓
Binoculares: B / mantener LB     Aumento: rueda o Z / X, cruceta ↑ ↓     Miran para donde el comandante acaba de cantar
Punto blanco: a dónde querés apuntar. Círculo: dónde pega el tiro
Cámara a su lugar: C / apretar stick derecho     Por la mira (Tiger, Abrams) o los binoculares: aumento
Enderezar si volcaste: Retroceso / botón Vista     Empezar de nuevo: F5 / mantener Menú
Minimapa: M / mantener cruceta ↑     Radar: N / mantener cruceta ↓     (prender y apagar; no por la mira)
Preguntarle al comandante qué ve: T / A
Pausa: Esc / tocar Menú     Nivel gráfico: G     Ver las formas de choque: F3",
);

/// Munición, su imagen y el icono de lo que hace. En la última opción de un tanque, que es la ametralladora, va el nombre del arma.
const PICTURES: [(&str, &str, Option<&str>); 14] = [
    ("Pzgr. 39", "pzgr_39", Some("piercing")),
    ("Pzgr. 40", "pzgr_40", Some("tungsten")),
    ("Sprgr. 39", "sprgr_39", Some("explosive")),
    ("MG 34", "mg_34", None),
    ("88 mm Pzgr. 39", "88_pzgr_39", Some("piercing")),
    ("88 mm Pzgr. 40", "88_pzgr_40", Some("tungsten")),
    ("88 mm Sprgr.", "88_sprgr", Some("explosive")),
    ("M61", "m61", Some("piercing")),
    ("M72", "m72", Some("piercing")),
    ("M48", "m48", Some("explosive")),
    ("M1919A4", "m1919a4", None),
    ("M829A1", "m829a1", Some("tungsten")),
    ("M830A1", "m830a1", Some("explosive")),
    ("M240", "m240", None),
];

/// Nombre que entra en el recuadro junto a la cantidad: el de la ametralladora del Sherman va sin la variante, y los del Tiger, sin el
/// calibre.
fn short(name: &str) -> &str {
    name.strip_suffix("A4").or(name.strip_prefix("88 mm ")).unwrap_or(name)
}

/// Lo que dice cada recuadro de un tanque.
fn slot_names(armament: &Armament) -> impl Iterator<Item = &str> {
    armament.cannon.weapon.rounds.iter().map(|round| round.name.as_str()).chain([armament.coaxial.weapon.name.as_str()])
}

const SLOT: Vec2 = Vec2::new(111.0, 65.0);

const MARKER_SIZE: f32 = 16.0;
const CROSSHAIR_SIZE: f32 = 5.0;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (spawn_hud, spawn_slot_row)).add_systems(
            Update,
            (
                update_dashboard,
                (fill_slots, update_slots).chain(),
                toggle_help.run_if(playing),
                write_help.run_if(resource_changed::<Lang>),
                (make_room, place_markers).after(CameraSet),
            ),
        );
    }
}

fn spawn_hud(mut commands: Commands) {
    let panel = |node: Node| {
        (
            // La fuente incluida en Bevy no tiene acentos: se usa la del sistema.
            TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(14.0)),
            TextColor(Color::srgba(1.0, 1.0, 1.0, 0.92)),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.42)),
            Node { position_type: PositionType::Absolute, padding: UiRect::all(px(8)), ..node },
        )
    };
    commands.spawn((Dashboard, Text::default(), panel(Node { bottom: px(12), left: px(12), ..default() })));
    // Aparece recién al tocar H.
    commands.spawn((Help, Text::default(), Visibility::Hidden, panel(Node { top: px(12), left: px(12), ..default() })));
    // Mira: a dónde se quiere apuntar.
    commands.spawn((
        Crosshair,
        Node {
            position_type: PositionType::Absolute,
            width: px(CROSSHAIR_SIZE),
            height: px(CROSSHAIR_SIZE),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
        Visibility::Hidden,
    ));
    commands.spawn((
        GunMarker,
        Node {
            position_type: PositionType::Absolute,
            width: px(MARKER_SIZE),
            height: px(MARKER_SIZE),
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BorderColor::all(Color::srgba(1.0, 0.85, 0.25, 0.95)),
        Visibility::Hidden,
    ));
}

fn update_dashboard(
    lang: Res<Lang>,
    player: Query<(&VehicleState, &Transform), With<Player>>,
    mut text: Single<&mut Text, With<Dashboard>>,
) {
    let Ok((state, transform)) = player.single() else { return };
    let gear = match state.drivetrain.gear {
        0 => "N".into(),
        -1 => "R".into(),
        gear => gear.to_string(),
    };
    let slope = (transform.rotation * Vec3::NEG_Z).y.asin().to_degrees();
    let (gear_name, slope_name) = lang.of((("gear", "slope"), ("marcha", "pendiente")));
    text.0 = format!(
        "{:.0} km/h   {gear_name} {gear}   {:.0} rpm   {slope_name} {slope:+.0}°",
        (state.motion.speed * 3.6).abs(),
        (state.drivetrain.rpm / 50.0).round() * 50.0,
    );
}

fn write_help(lang: Res<Lang>, mut help: Single<&mut Text, With<Help>>) {
    help.0 = lang.of(HELP).into();
}

fn toggle_help(keys: Res<ButtonInput<KeyCode>>, mut help: Single<&mut Visibility, With<Help>>) {
    if keys.just_pressed(KeyCode::KeyH) {
        help.toggle_visible_hidden();
    }
}

/// Por la mira solo quedan los aparatos de puntería: se va la ayuda y los recuadros pasan al costado, fuera del círculo. Con los
/// binoculares no se tira, así que tampoco van los recuadros. En la pausa se van los textos, que si no se pisan con el menú.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn make_room(
    eyepiece: Eyepiece,
    mission: Res<Mission>,
    menu: Option<Res<Menu>>,
    mut nodes: Query<(&mut Node, Has<SlotRow>, Has<Help>), Or<(With<SlotRow>, With<Help>, With<Dashboard>)>>,
) {
    let paused = menu.as_ref().is_some_and(|menu| menu.open());
    if !eyepiece.sight.is_changed()
        && !eyepiece.binoculars.is_changed()
        && !mission.is_changed()
        && !menu.is_some_and(|menu| menu.is_changed())
    {
        return;
    }
    for (mut node, slots, help) in &mut nodes {
        let mut wanted = node.clone();
        if slots {
            (wanted.flex_direction, wanted.width, wanted.right) = match eyepiece.sight.active {
                true => (FlexDirection::Column, auto(), px(14)),
                false => (FlexDirection::Row, percent(100), auto()),
            };
            wanted.row_gap = px(6);
            wanted.display = if eyepiece.binoculars.active { Display::None } else { Display::Flex };
        } else {
            let hidden = paused || (help && (eyepiece.up() || mission.over()));
            wanted.display = if hidden { Display::None } else { Display::Flex };
        }
        node.set_if_neq(wanted);
    }
}

/// Ubica la mira y la marca del cañón. Esta última muestra dónde pegaría el tiro: calcula la trayectoria entera.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn place_markers(
    fixed: Res<Time<Fixed>>,
    eyepiece: Eyepiece,
    mut scene: Scene,
    weather: Res<Weather>,
    player: Query<(Entity, &Tank, &Turret, &Armament, &Transform, &LinearVelocity), (With<Player>, Without<Dying>)>,
    camera: Single<(&Camera, &Transform), With<Orbit>>,
    mut markers: Query<(&mut Node, &mut Visibility, Has<GunMarker>), Or<(With<GunMarker>, With<Crosshair>)>>,
) {
    let Some((tank, Tank(spec), turret, armament, transform, velocity)) = player.single().ok().filter(|_| !eyepiece.up()) else {
        markers.iter_mut().for_each(|(_, mut visibility, _)| *visibility = Visibility::Hidden);
        return;
    };
    let (camera, view) = *camera;
    let lens = GlobalTransform::from(*view);
    let muzzles = muzzles(spec, &turret.between_steps(fixed.overstep_fraction()), *transform);
    let (muzzle, axis) = muzzles[armament.on_coaxial() as usize];
    let round = &armament.active().weapon.rounds[armament.active().selected()];
    let reach = turret.target.map_or(1500.0, |target| target.distance(muzzle));
    let shot = Shot::fire(round, muzzle.as_dvec3(), axis.as_dvec3(), velocity.0.as_dvec3());
    let strike = scene.predict(shot, &weather.0, tank, reach);
    for (mut node, mut visibility, gun) in &mut markers {
        let (point, size) =
            if gun { (strike, MARKER_SIZE) } else { (view.translation + aim_direction(view) * 1000.0, CROSSHAIR_SIZE) };
        *visibility = Visibility::Hidden;
        if let Ok(position) = camera.world_to_viewport(&lens, point) {
            node.left = px(position.x - size / 2.0);
            node.top = px(position.y - size / 2.0);
            *visibility = Visibility::Inherited;
        }
    }
}

fn spawn_slot_row(mut commands: Commands) {
    commands.spawn((
        SlotRow,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            bottom: px(14),
            justify_content: JustifyContent::Center,
            column_gap: px(6),
            ..default()
        },
    ));
}

/// Los recuadros de abajo: las municiones del cañón y la ametralladora del tanque que se maneja.
fn fill_slots(
    mut commands: Commands,
    assets: Res<AssetServer>,
    row: Single<Entity, With<SlotRow>>,
    player: Query<&Armament, (With<Player>, Added<Armament>)>,
) {
    let Ok(armament) = player.single() else { return };
    let text = |size: f32, alpha: f32| {
        (
            TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(size)),
            TextColor(Color::srgba(1.0, 1.0, 1.0, alpha)),
        )
    };
    let whole = Node { position_type: PositionType::Absolute, width: px(SLOT.x), height: px(SLOT.y), ..default() };
    let picture = |file: String| {
        (
            ImageNode::new(assets.load(file)),
            Node { position_type: PositionType::Absolute, left: px(5), top: px(3), width: px(101), height: px(38), ..default() },
        )
    };
    commands.entity(*row).despawn_children().with_children(|row| {
        for (i, name) in slot_names(armament).enumerate() {
            let picked = PICTURES.iter().find(|(own, ..)| *own == name);
            let Some(&(_, file, icon)) = picked else { continue };
            row.spawn((
                Slot(i),
                Node {
                    // El borde se suma por fuera, para que el contenido no se corra.
                    width: px(SLOT.x + 4.0),
                    height: px(SLOT.y + 4.0),
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::all(px(4)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.03, 0.03, 0.03, 0.72)),
                BorderColor::all(Color::NONE),
            ))
            .with_children(|slot| {
                slot.spawn(picture(format!("textures/hud/{file}_off.png")));
                // Lo que ya está listo: se descubre de izquierda a derecha durante la recarga.
                slot.spawn((
                    SlotReady(i),
                    Node { overflow: Overflow::clip(), ..whole.clone() },
                    BackgroundColor(Color::srgba(0.95, 0.86, 0.68, 0.26)),
                ))
                .with_child(picture(format!("textures/hud/{file}.png")));
                // Debajo de la punta, en el hueco que deja el dibujo inclinado.
                if let Some(icon) = icon {
                    slot.spawn((
                        ImageNode::new(assets.load(format!("textures/hud/icon_{icon}.png"))),
                        Node {
                            position_type: PositionType::Absolute,
                            right: px(6),
                            top: px(27),
                            width: px(22),
                            height: px(17),
                            ..default()
                        },
                    ));
                }
                slot.spawn((
                    Text::new((i + 1).to_string()),
                    text(10.0, 0.7),
                    Node { position_type: PositionType::Absolute, left: px(5), top: px(2), ..default() },
                ));
                slot.spawn((
                    Text::new(short(name)),
                    text(11.0, 0.95),
                    Node { position_type: PositionType::Absolute, left: px(6), bottom: px(5), ..default() },
                ));
                slot.spawn((
                    SlotCount(i),
                    Text::default(),
                    text(11.0, 0.95),
                    Node { position_type: PositionType::Absolute, right: px(6), bottom: px(5), ..default() },
                ));
            });
        }
    });
}

fn update_slots(
    lang: Res<Lang>,
    player: Query<&Armament, With<Player>>,
    mut frames: Query<(&Slot, &mut BorderColor)>,
    mut ready: Query<(&SlotReady, &mut Node)>,
    mut counts: Query<(&SlotCount, &mut Text)>,
) {
    let Ok(armament) = player.single() else { return };
    // El arma a la que pertenece cada recuadro, si ahora tiene puesta esa munición.
    let gun = |slot: usize| -> Option<&Gun> {
        if slot + 1 == armament.slots() {
            Some(&armament.coaxial)
        } else {
            Some(&armament.cannon).filter(|cannon| cannon.selected() == slot)
        }
    };
    for (&Slot(i), mut border) in &mut frames {
        let color = if i == armament.slot() { Color::srgb(1.0, 0.80, 0.25) } else { Color::srgba(1.0, 1.0, 1.0, 0.16) };
        border.set_if_neq(BorderColor::all(color));
    }
    for (&SlotReady(i), mut node) in &mut ready {
        let part = match gun(i).and_then(Gun::progress) {
            Some(progress) => progress as f32,
            None if armament.remaining(i) == 0 => 0.0,
            None => 1.0,
        };
        let width = px(SLOT.x * part);
        if node.width != width {
            node.width = width;
        }
    }
    for (&SlotCount(i), mut text) in &mut counts {
        // Puestos y guardados; las municiones que no están en el cañón muestran solo el total.
        let label = match gun(i) {
            _ if armament.remaining(i) == 0 => lang.of(("empty", "agotada")).into(),
            Some(gun) => format!("{} / {}", gun.loaded(), armament.remaining(i) - gun.loaded()),
            None => armament.remaining(i).to_string(),
        };
        if text.0 != label {
            text.0 = label;
        }
    }
}

#[cfg(test)]
mod tests {
    use map::Model;

    use super::*;

    /// Cada munición de cada tanque tiene su imagen, encendida y apagada.
    #[test]
    fn every_round_has_its_picture() {
        for model in Model::ALL {
            let armament = Armament::usual(model);
            assert_eq!(slot_names(&armament).count(), armament.slots());
            for name in slot_names(&armament) {
                let (_, file, _) = PICTURES.iter().find(|(own, ..)| *own == name).unwrap_or_else(|| panic!("falta {name}"));
                for file in [format!("{file}.png"), format!("{file}_off.png")] {
                    let path = format!("{}/../../assets/textures/hud/{file}", env!("CARGO_MANIFEST_DIR"));
                    assert!(std::path::Path::new(&path).exists(), "falta {file}");
                }
            }
        }
    }
}
