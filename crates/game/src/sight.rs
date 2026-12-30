//! Las miras: lo que ve el artillero por el tubo.
//!
//! En las dos primeras la imagen está fija al cañón, así que se mueve a la velocidad de la torreta. Hay tres clases:
//!
//! - **De disco** (`Reticle::Dial`, la TZF 4 del Panzer II y la TZF 9c del Tiger). El jugador lleva el triángulo al blanco y pone la
//!   distancia: al aumentarla el triángulo baja y el cañón sube lo que dice la tabla de tiro. La del Tiger tiene dos aumentos.
//! - **De rayas** (`Reticle::Lines`, el telescopio del Sherman). No hay nada que girar: la cruz es el eje del cañón y debajo hay una
//!   raya cada 400 yardas. El jugador levanta el cañón hasta que la raya de la distancia queda sobre el blanco.
//! - **Con láser y computadora** (`Reticle::Laser`, la del Abrams). La imagen está estabilizada: se lleva el punto al blanco y listo. El
//!   láser mide la distancia una vez por segundo y el cañón se corre solo por la caída, por el movimiento del blanco y del tanque
//!   propio, y porque la mira no está en el mismo lugar que él. Un cuadradito avisa que ya llegó. Tiene dos aumentos.
//!
//! En las dos primeras, como la mira está a un costado del cañón y apunta paralela a él, de cerca el tiro pega un poco corrido, igual que en la real.

use std::f32::consts::FRAC_PI_4;

use avian3d::prelude::*;
use bevy::{anti_alias::taa::TemporalAntiAliasing, light::CascadeShadowConfig, prelude::*};

use map::noise::fbm;

use crate::{
    binoculars::Eyepiece,
    camera::{self, FixedView, Follow, Orbit, Shake, hull_slope, orbit_towards},
    controls::{CameraInput, Player},
    damage::Dying,
    lang::Lang,
    vehicle::{
        Fitness, Tank, Turret,
        spec::{Reticle, SightSpec},
        turret::{angle_difference, gun_pose, wrap_angle},
    },
    weapons::{
        Armament,
        projectile::{Scene, Surface},
    },
    world::sun_shadows,
};

/// Parte del alto de la pantalla que ocupa el campo de visión.
const FIELD: f32 = 0.95;
/// Un punto del dial, en metros: en las escalas largas, el doble.
const STEP: f32 = 50.0;
/// Desde qué distancia máxima una escala es larga. El disco de la TZF 9 está marcado cada 100 metros.
const LONG: f32 = 2000.0;
/// Cuánto puede adelantarse el pedido del jugador a la torreta, en radianes. Así, al soltar el stick se detiene enseguida.
const LEAD: f32 = 0.026;
/// Campo de visión para el que están elegidas las velocidades del stick y del mouse, en grados.
const FINE_FIELD: f32 = 12.0;
/// Distancia a la que se manda apuntar el cañón: tan lejos que da lo mismo desde dónde se mida.
const FAR: f32 = 20_000.0;
/// Milésimas (de 6400 en el círculo) que abarca la imagen de los triángulos, y grados que gira el disco en toda la escala.
/// Son las de `tools/textures/build_sight.py`.
const MARKS_SPAN: f32 = 64.0;
const SWEEP: f32 = 150.0;
/// Segundos entre un pulso del láser y el siguiente: el del M1A2 admite uno por segundo (afvdatabase.com/usa/m1abrams.html).
const PULSE: f32 = 1.0;
/// Error del cañón, en radianes, con el que ya se puede tirar: 30 cm a 1.000 m. ESTIMADO.
const ON_TARGET: f32 = 0.0003;

#[derive(Resource)]
pub struct Sight {
    pub active: bool,
    /// Distancia puesta, en metros. En las miras de rayas, la que se estimó al entrar.
    pub range: f32,
    /// Hacia dónde se quiere llevar el triángulo, en el mundo y en radianes.
    yaw: f32,
    pitch: f32,
    /// Inclinación del casco hacia donde se mira, suavizada.
    slope: f32,
    /// Cuánto está bajado el triángulo respecto del eje del cañón, en radianes, y giro del disco, en grados.
    drop: f32,
    dial: f32,
    /// Aumento menor, en las que tienen dos.
    pub wide: bool,
    /// Lo de la mira con láser: segundos hasta el próximo pulso, tanque al que le pegó y si el cañón ya está en su lugar.
    pulse: f32,
    mark: Option<Entity>,
    pub ready: bool,
}

impl Sight {
    /// Campo de visión con el aumento elegido, en grados.
    fn field(&self, spec: &SightSpec) -> f32 {
        spec.wide.filter(|_| self.wide).unwrap_or(spec.field)
    }

    /// Pone la marca en una dirección.
    #[cfg(test)]
    pub fn look_at(&mut self, toward: Vec3) {
        (self.yaw, self.pitch) = angles(toward);
    }

    /// Sale de la mira y devuelve el lente de la cámara.
    pub fn leave(&mut self, projection: &mut Projection) {
        self.active = false;
        bare_eye(projection);
    }
}

/// El lente de la tercera persona.
pub fn bare_eye(projection: &mut Projection) {
    if let Projection::Perspective(lens) = projection {
        lens.fov = FRAC_PI_4;
    }
}

impl Default for Sight {
    fn default() -> Self {
        Self {
            active: false,
            range: 400.0,
            yaw: 0.0,
            pitch: 0.0,
            slope: 0.0,
            drop: 0.0,
            dial: 0.0,
            wide: false,
            pulse: 0.0,
            mark: None,
            ready: false,
        }
    }
}

impl SightSpec {
    /// Metros que se mueve el disco con cada toque.
    fn step(&self) -> f32 {
        if self.reticle == Reticle::Dial && self.max_range > LONG { 2.0 * STEP } else { STEP }
    }

    /// Hasta dónde llega la escala del arma elegida.
    fn reach(&self, armament: &Armament) -> f32 {
        self.coaxial_range.filter(|_| armament.on_coaxial()).unwrap_or(self.max_range)
    }
}

pub fn direction(yaw: f32, pitch: f32) -> Vec3 {
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0) * Vec3::NEG_Z
}

/// Giro y elevación de una dirección.
pub fn angles(direction: Vec3) -> (f32, f32) {
    let direction = direction.normalize_or(Vec3::NEG_Z);
    (f32::atan2(-direction.x, -direction.z), direction.y.asin())
}

/// Ubicación del objetivo de la mira, que mira para donde el cañón.
fn lens<'a>(tank: &'a Tank, turret: &Turret, place: Transform) -> Option<(Transform, &'a SightSpec)> {
    let spec = tank.0.turret.sight.as_ref()?;
    let gun = gun_pose(&tank.0.turret, turret, place);
    if spec.reticle != Reticle::Laser {
        return Some((gun * Transform::from_translation(spec.position.into()), spec));
    }
    // Esta va en el techo de la torreta y no sube ni baja con el cañón.
    let level = gun_pose(&tank.0.turret, &turret.level(), place);
    Some((Transform::from_translation(level.transform_point(spec.position.into())).with_rotation(gun.rotation), spec))
}

/// Entra y sale de la mira.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn toggle(
    time: Res<Time<Fixed>>,
    input: Res<CameraInput>,
    fixed: Option<Res<FixedView>>,
    mut sight: ResMut<Sight>,
    mut player: Query<(&Tank, &Fitness, &Turret, &Transform, &mut Armament, Has<Dying>), With<Player>>,
    camera: Single<(&mut Orbit, &mut Follow, Option<&mut Projection>)>,
) {
    let Ok((tank, fitness, turret, place, mut armament, dying)) = player.single_mut() else { return };
    // Con el tanque destruido, o la mira rota, se sale solo, y no se vuelve a entrar.
    let wanted = if dying || !fitness.sight { sight.active } else { input.sight };
    if !wanted || fixed.is_some() {
        return;
    }
    let Some((eye, spec)) = lens(tank, &turret.between_steps(time.overstep_fraction()), *place) else { return };
    let (mut orbit, mut follow, projection) = camera.into_inner();
    sight.active = !sight.active;
    if sight.active {
        // Sigue apuntando a lo mismo que afuera, con la distancia que el artillero ya había estimado.
        let target = turret.target.unwrap_or(eye.translation + eye.forward() * sight.range) - eye.translation;
        (sight.yaw, sight.pitch) = angles(target);
        sight.slope = hull_slope(place.rotation, sight.yaw);
        // La de disco arranca con el aumento menor, que es para buscar; la de láser, con el mayor.
        (sight.pulse, sight.mark, sight.wide) = (0.0, None, spec.reticle == Reticle::Dial && spec.wide.is_some());
        sight.range = ((target.length() / spec.step()).round() * spec.step()).clamp(STEP, spec.reach(&armament));
        if spec.reticle == Reticle::Lines {
            // El cañón no se mueve: ya estaba levantado para esa distancia, y ahora lo que manda es su eje.
            sight.pitch += elevation(&armament, target.length());
        }
    } else {
        armament.sight = None;
        *follow = Follow::default();
        let drop = if spec.reticle == Reticle::Lines { elevation(&armament, sight.range) } else { 0.0 };
        let focus = place.translation + Vec3::Y * tank.0.camera.0;
        orbit_towards(&mut orbit, focus, eye.translation + direction(sight.yaw, sight.pitch - drop) * sight.range);
        if let Some(mut projection) = projection {
            sight.leave(&mut projection);
        }
    }
}

/// Cuánto hay que levantar el arma elegida para una distancia, en radianes.
fn elevation(armament: &Armament, range: f32) -> f32 {
    let table = armament.active().table();
    table.at((range as f64).min(table.max_range())).map_or(0.0, |solution| solution.elevation as f32)
}

/// El láser: mide a qué distancia está lo que hay bajo la marca y reconoce si es un tanque.
pub fn lase(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut sight: ResMut<Sight>,
    mut scene: Scene,
    player: Query<(Entity, &Tank, &Turret, &Transform), With<Player>>,
) {
    let Ok((owner, tank, turret, place)) = player.single() else { return };
    let Some((eye, spec)) = lens(tank, &turret.between_steps(fixed.overstep_fraction()), *place) else { return };
    if !sight.active || spec.reticle != Reticle::Laser {
        return;
    }
    sight.pulse -= time.delta_secs();
    if sight.pulse > 0.0 {
        return;
    }
    sight.pulse = PULSE;
    let ahead = direction(sight.yaw, sight.pitch);
    let contact = scene.sweep(eye.translation, eye.translation + ahead * spec.max_range, Some(owner), false);
    // Contra el cielo no vuelve nada: queda la distancia anterior.
    sight.mark = contact.as_ref().filter(|contact| contact.surface == Surface::Steel).map(|contact| contact.body);
    if let Some(contact) = contact {
        sight.range = contact.point.distance(eye.translation);
    }
}

/// Mueve el arma según el jugador y pone la cámara en el ocular.
#[expect(clippy::type_complexity, clippy::too_many_arguments, reason = "sistema de Bevy")]
pub fn look_through(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    input: Res<CameraInput>,
    mut shake: ResMut<Shake>,
    mut sight: ResMut<Sight>,
    mut player: Query<(Entity, &Tank, &mut Turret, &Transform, &mut Armament), (With<Player>, Without<Orbit>)>,
    speeds: Query<&LinearVelocity>,
    camera: Single<(&mut Transform, Option<&Camera>, Option<&mut Projection>), With<Orbit>>,
) {
    let Ok((owner, tank, mut turret, place, mut armament)) = player.single_mut() else { return };
    if !sight.active {
        return;
    }
    let dt = time.delta_secs();
    let Some((eye, spec)) = lens(tank, &turret.between_steps(fixed.overstep_fraction()), *place) else { return };
    let ease = |rate: f32| 1.0 - (-dt * rate).exp();

    if input.recenter && spec.wide.is_some() {
        sight.wide = !sight.wide;
    }
    let raised = match spec.reticle {
        Reticle::Dial => {
            if input.zoom != 0 && spec.wide.is_some() {
                sight.wide = input.zoom < 0;
            }
            sight.range = (sight.range + (input.range + input.wheel) as f32 * spec.step()).clamp(0.0, spec.reach(&armament));
            armament.sight = Some(sight.range as f64);
            elevation(&armament, sight.range)
        }
        // Se apunta con el eje del cañón: la caída la corrige el jugador con las rayas.
        Reticle::Lines => {
            armament.sight = Some(0.0);
            0.0
        }
        Reticle::Laser => {
            // La rueda, que en la de disco pone la distancia, acá cambia el aumento.
            let zoom = input.zoom + input.wheel;
            if zoom != 0 {
                sight.wide = zoom < 0;
            }
            armament.sight = Some(sight.range as f64);
            elevation(&armament, sight.range)
        }
    };
    // Lo que se corre el blanco durante el vuelo, descontando la velocidad que el proyectil hereda del tanque.
    let lead = if spec.reticle == Reticle::Laser {
        let table = armament.active().table();
        let flight = table.at((sight.range as f64).min(table.max_range())).map_or(0.0, |solution| solution.time as f32);
        let speed = |tank: Option<Entity>| tank.and_then(|tank| speeds.get(tank).ok()).map_or(Vec3::ZERO, |speed| speed.0);
        (speed(sight.mark) - speed(Some(owner))).with_y(0.0) * flight
    } else {
        Vec3::ZERO
    };
    // Hacia dónde mira el arma respecto de lo que se le pide, en giro y elevación.
    let gap = if spec.reticle == Reticle::Laser {
        let aim = eye.translation + direction(sight.yaw, sight.pitch) * sight.range + lead;
        let ficha = &tank.0.turret;
        let gun = gun_pose(ficha, &turret.between_steps(fixed.overstep_fraction()), *place);
        let (yaw, pitch) = angles(aim - gun.transform_point(Vec3::X * ficha.barrel.0));
        let (own_yaw, own_pitch) = angles(*gun.forward());
        Vec2::new(angle_difference(own_yaw, yaw), own_pitch - pitch - raised)
    } else {
        Vec2::ZERO
    };
    sight.ready = gap.length() < ON_TARGET && armament.active().loaded() > 0;
    sight.drop += (raised - sight.drop) * ease(14.0);
    // Las dos escalas están en el mismo disco, una enfrente de la otra.
    let dial = SWEEP * sight.range / spec.max_range + if armament.on_coaxial() { 180.0 } else { 0.0 };
    sight.dial += (dial - sight.dial) * ease(10.0);

    if input.fine != Vec2::ZERO {
        // Lo que la mira tendría en el centro si se moviera junto con el arma.
        let (yaw, pitch) = if spec.reticle == Reticle::Laser {
            (sight.yaw + gap.x, sight.pitch + gap.y)
        } else {
            let (yaw, pitch) = angles(*eye.forward());
            (yaw, pitch - sight.drop)
        };
        // Con mucho aumento, el mismo toque mueve menos.
        let fine = input.fine * (sight.field(spec) / FINE_FIELD).min(1.0);
        sight.yaw = wrap_angle(yaw + angle_difference(sight.yaw + fine.x, yaw).clamp(-LEAD, LEAD));
        sight.pitch = pitch + (sight.pitch - fine.y - pitch).clamp(-LEAD, LEAD);
    }
    let slope = hull_slope(place.rotation, sight.yaw);
    sight.slope += (slope - sight.slope) * ease(3.0);
    let (lowest, highest) = tank.0.turret.elevation;
    let base = sight.slope - raised;
    sight.pitch = sight.pitch.clamp(lowest.to_radians() + base, highest.to_radians() + base);
    let ahead = direction(sight.yaw, sight.pitch);
    let reach = if spec.reticle == Reticle::Laser { sight.range } else { FAR };
    turret.target = Some(eye.translation + ahead * reach + lead);

    let (mut view, camera, projection) = camera.into_inner();
    *view = eye;
    if spec.reticle == Reticle::Laser {
        view.rotation = Quat::from_rotation_arc(*eye.forward(), ahead) * eye.rotation;
    }
    if shake.0 > 1e-3 {
        let t = time.elapsed_secs() * 14.0;
        view.rotation *=
            Quat::from_euler(EulerRot::YXZ, fbm(t, 0.0, 2, 1) * shake.0 * 0.02, fbm(t, 9.0, 2, 2) * shake.0 * 0.02, 0.0);
        shake.0 *= (-dt * 3.5).exp();
    }
    if let Some(mut projection) = projection
        && let Projection::Perspective(lens) = &mut *projection
    {
        let size = camera.and_then(Camera::logical_viewport_size).unwrap_or(Vec2::ONE);
        lens.fov = 2.0 * half_height(sight.field(spec), size).atan();
    }
}

/// Lado del cuadrado que ocupa el campo de visión, en puntos.
pub fn field(screen: Vec2) -> f32 {
    screen.min_element() * FIELD
}

/// Tangente de la mitad del ángulo vertical de la cámara, para que el círculo abarque el campo real de la mira.
pub fn half_height(degrees: f32, screen: Vec2) -> f32 {
    (degrees.to_radians() / 2.0).tan() * screen.y / field(screen)
}

/// Por la mira y por los binoculares se ve lejos: las sombras tienen que llegar hasta ahí. Y al cambiar de vista no sirve la imagen anterior.
fn adapt_view(
    eyepiece: Eyepiece,
    mut was: Local<(bool, bool)>,
    mut shadows: Query<&mut CascadeShadowConfig>,
    mut smoothing: Query<&mut TemporalAntiAliasing>,
) {
    let now = (eyepiece.sight.active, eyepiece.binoculars.active);
    if std::mem::replace(&mut *was, now) == now {
        return;
    }
    shadows.iter_mut().for_each(|mut shadows| *shadows = sun_shadows(eyepiece.up()));
    smoothing.iter_mut().for_each(|mut smoothing| smoothing.reset = true);
}

/// Dibujo de la mira.
pub struct SightHudPlugin;

impl Plugin for SightHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_reticle).add_systems(Update, (draw_reticle, adapt_view).after(camera::CameraSet));
    }
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Glass {
    Tube,
    /// El disco de distancias, y el de la escala larga.
    Plate,
    LongPlate,
    Marks,
    Pointer,
    /// Retícula de rayas: abarca todo el campo.
    Lines,
    /// La de la mira con láser, su distancia y el aviso de que se puede tirar.
    Laser,
    Digits,
    Ready,
    Reading,
}

#[derive(Component)]
struct ReticleImage;

/// Color de los números que la mira con láser proyecta sobre la imagen.
const AMBER: Color = Color::srgb(1.0, 0.36, 0.10);

fn spawn_reticle(mut commands: Commands, assets: Res<AssetServer>) {
    let free = Node { position_type: PositionType::Absolute, ..default() };
    let image = |file: &str| ImageNode::new(assets.load(format!("textures/hud/sight_{file}.png")));
    commands
        .spawn((
            ReticleImage,
            Node { width: percent(100), height: percent(100), overflow: Overflow::clip(), ..free.clone() },
            // Detrás de los demás indicadores.
            GlobalZIndex(-1),
            Visibility::Hidden,
        ))
        .with_children(|glass| {
            glass.spawn((Glass::Plate, image("plate"), free.clone()));
            glass.spawn((Glass::LongPlate, image("plate_long"), free.clone()));
            glass.spawn((Glass::Marks, image("marks"), free.clone()));
            glass.spawn((Glass::Lines, image("lines"), free.clone()));
            glass.spawn((Glass::Laser, image("laser"), free.clone()));
            glass.spawn((
                Glass::Digits,
                Text::default(),
                TextFont::from(FontSource::monospace()).with_font_size(FontSize::Px(30.0)),
                TextColor(AMBER),
                free.clone(),
            ));
            glass.spawn((Glass::Ready, Node { border: UiRect::all(px(2)), ..free.clone() }, BorderColor::all(AMBER)));
            // El contorno, enorme, tapa todo lo que queda fuera del tubo.
            glass.spawn((Glass::Tube, image("tube"), free.clone(), Outline::new(px(4000), px(-1), Color::srgb_u8(4, 5, 3))));
            glass.spawn((Glass::Pointer, image("pointer"), free.clone()));
            glass.spawn((
                Glass::Reading,
                Text::default(),
                TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(15.0)),
                TextColor(Color::srgba(1.0, 0.94, 0.83, 0.85)),
                free,
            ));
        });
}

fn draw_reticle(
    sight: Res<Sight>,
    lang: Res<Lang>,
    player: Query<&Tank, With<Player>>,
    camera: Single<&Camera, With<Orbit>>,
    mut reticle: Single<&mut Visibility, With<ReticleImage>>,
    mut parts: Query<(&Glass, &mut Node, &mut UiTransform, Option<&mut Text>)>,
) {
    **reticle = if sight.active { Visibility::Inherited } else { Visibility::Hidden };
    let Some(screen) = camera.logical_viewport_size().filter(|_| sight.active) else { return };
    let Some(spec) = player.single().ok().and_then(|tank| tank.0.turret.sight.as_ref()) else { return };
    let (side, center) = (field(screen), screen / 2.0);
    // Puntos de pantalla por unidad de tangente.
    let scale = center.y / half_height(sight.field(spec), screen);
    let marks = scale * (MARKS_SPAN * std::f32::consts::TAU / 6400.0).tan();
    for (part, mut node, mut turn, text) in &mut parts {
        let own = match part {
            Glass::Plate => spec.reticle == Reticle::Dial && spec.max_range <= LONG,
            Glass::LongPlate => spec.reticle == Reticle::Dial && spec.max_range > LONG,
            Glass::Marks | Glass::Pointer => spec.reticle == Reticle::Dial,
            Glass::Lines => spec.reticle == Reticle::Lines,
            Glass::Laser | Glass::Digits => spec.reticle == Reticle::Laser,
            Glass::Ready => spec.reticle == Reticle::Laser && sight.ready,
            Glass::Tube | Glass::Reading => true,
        };
        node.display = if own { Display::Flex } else { Display::None };
        let (middle, size) = match part {
            Glass::Tube | Glass::Lines | Glass::Laser => (center, Vec2::splat(side)),
            Glass::Plate | Glass::LongPlate => {
                turn.rotation = Rot2::degrees(-sight.dial);
                (center, Vec2::splat(side))
            }
            Glass::Marks => (center + Vec2::Y * scale * sight.drop.tan(), Vec2::splat(marks)),
            Glass::Pointer => (center - Vec2::Y * side * 0.45, Vec2::new(side * 0.024, side * 0.09)),
            Glass::Digits => {
                if let Some(mut text) = text {
                    text.set_if_neq(Text(format!("{:04.0}", (sight.range / 10.0).round() * 10.0)));
                }
                (node.left, node.top) = (px(center.x - 36.0), px(center.y + side * 0.30));
                continue;
            }
            Glass::Ready => (center + Vec2::new(-56.0, side * 0.30 + 11.0), Vec2::splat(15.0)),
            Glass::Reading => {
                if let Some(mut text) = text {
                    text.set_if_neq(Text(match spec.reticle {
                        Reticle::Dial => {
                            let zoom = match (spec.wide.is_some(), sight.wide) {
                                (false, _) => "",
                                (true, true) => lang.of(("\n2.5×", "\n2,5×")),
                                (true, false) => "\n5×",
                            };
                            format!("{}\n{:.0} m{zoom}", lang.of(("Range", "Distancia")), sight.range)
                        }
                        Reticle::Laser => {
                            let zoom = if sight.wide { 3 } else { 10 };
                            format!("{}\n{:.0} m\n{zoom}×", lang.of(("Laser range", "Distancia por láser")), sight.range)
                        }
                        // La escala está en cientos de yardas.
                        Reticle::Lines => {
                            let (label, yards) = lang.of((("Estimated range", "yd"), ("Distancia estimada", "yardas")));
                            format!("{label}\n{:.0} {yards}\n{:.0} m", (sight.range / 0.9144 / STEP).round() * STEP, sight.range)
                        }
                    }));
                }
                (node.left, node.top) = (px(24), px(center.y - 20.0));
                continue;
            }
        };
        (node.width, node.height) = (px(size.x), px(size.y));
        (node.left, node.top) = (px(middle.x - size.x / 2.0), px(middle.y - size.y / 2.0));
    }
}
