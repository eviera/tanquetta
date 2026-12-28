//! Las miras: lo que ve el artillero por el tubo, fijo al cañón.
//!
//! La imagen acompaña al arma, así que se mueve a la velocidad de la torreta. Hay dos clases:
//!
//! - **De disco** (`Reticle::Dial`, la TZF 4 del Panzer II). El jugador lleva el triángulo al blanco y pone la distancia: al
//!   aumentarla el triángulo baja y el cañón sube lo que dice la tabla de tiro.
//! - **De rayas** (`Reticle::Lines`, el telescopio del Sherman). No hay nada que girar: la cruz es el eje del cañón y debajo hay una
//!   raya cada 400 yardas. El jugador levanta el cañón hasta que la raya de la distancia queda sobre el blanco.
//!
//! Como la mira está a un costado del cañón y apunta paralela a él, de cerca el tiro pega un poco corrido, igual que en la real.

use std::f32::consts::FRAC_PI_4;

use bevy::{anti_alias::taa::TemporalAntiAliasing, light::CascadeShadowConfig, prelude::*};

use map::noise::fbm;

use crate::{
    camera::{self, FixedView, Follow, Orbit, Shake, hull_slope, orbit_towards},
    controls::{CameraInput, Player},
    lang::Lang,
    vehicle::{
        Tank, Turret,
        spec::{Reticle, SightSpec},
        turret::{angle_difference, gun_pose, wrap_angle},
    },
    weapons::Armament,
    world::sun_shadows,
};

/// Parte del alto de la pantalla que ocupa el campo de visión.
const FIELD: f32 = 0.95;
/// Un punto del dial, en metros.
const STEP: f32 = 50.0;
/// Cuánto puede adelantarse el pedido del jugador a la torreta, en radianes. Así, al soltar el stick se detiene enseguida.
const LEAD: f32 = 0.026;
/// Distancia a la que se manda apuntar el cañón: tan lejos que da lo mismo desde dónde se mida.
const FAR: f32 = 20_000.0;
/// Milésimas (de 6400 en el círculo) que abarca la imagen de los triángulos, y grados que gira el disco en toda la escala.
/// Son las de `tools/textures/build_sight.py`.
const MARKS_SPAN: f32 = 64.0;
const SWEEP: f32 = 150.0;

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
}

impl Sight {
    /// Sale de la mira y devuelve el lente de la cámara.
    pub fn leave(&mut self, projection: &mut Projection) {
        self.active = false;
        if let Projection::Perspective(lens) = projection {
            lens.fov = FRAC_PI_4;
        }
    }
}

impl Default for Sight {
    fn default() -> Self {
        Self { active: false, range: 400.0, yaw: 0.0, pitch: 0.0, slope: 0.0, drop: 0.0, dial: 0.0 }
    }
}

fn direction(yaw: f32, pitch: f32) -> Vec3 {
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0) * Vec3::NEG_Z
}

/// Giro y elevación de una dirección.
pub fn angles(direction: Vec3) -> (f32, f32) {
    let direction = direction.normalize_or(Vec3::NEG_Z);
    (f32::atan2(-direction.x, -direction.z), direction.y.asin())
}

/// Ubicación del objetivo de la mira, que se mueve con el cañón.
fn lens<'a>(tank: &'a Tank, turret: &Turret, place: Transform) -> Option<(Transform, &'a SightSpec)> {
    let spec = tank.0.turret.sight.as_ref()?;
    Some((gun_pose(&tank.0.turret, turret, place) * Transform::from_translation(spec.position.into()), spec))
}

/// Entra y sale de la mira.
pub fn toggle(
    time: Res<Time<Fixed>>,
    input: Res<CameraInput>,
    fixed: Option<Res<FixedView>>,
    mut sight: ResMut<Sight>,
    mut player: Query<(&Tank, &Turret, &Transform, &mut Armament), With<Player>>,
    camera: Single<(&mut Orbit, &mut Follow, Option<&mut Projection>)>,
) {
    let Ok((tank, turret, place, mut armament)) = player.single_mut() else { return };
    if !input.sight || fixed.is_some() {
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
        sight.range = ((target.length() / STEP).round() * STEP).clamp(STEP, spec.max_range);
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

/// Mueve el arma según el jugador y pone la cámara en el ocular.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn look_through(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    input: Res<CameraInput>,
    mut shake: ResMut<Shake>,
    mut sight: ResMut<Sight>,
    mut player: Query<(&Tank, &mut Turret, &Transform, &mut Armament), (With<Player>, Without<Orbit>)>,
    camera: Single<(&mut Transform, Option<&Camera>, Option<&mut Projection>), With<Orbit>>,
) {
    let Ok((tank, mut turret, place, mut armament)) = player.single_mut() else { return };
    if !sight.active {
        return;
    }
    let dt = time.delta_secs();
    let Some((eye, spec)) = lens(tank, &turret.between_steps(fixed.overstep_fraction()), *place) else { return };
    let ease = |rate: f32| 1.0 - (-dt * rate).exp();

    let raised = match spec.reticle {
        Reticle::Dial => {
            sight.range = (sight.range + input.range as f32 * STEP).clamp(0.0, spec.max_range);
            armament.sight = Some(sight.range as f64);
            elevation(&armament, sight.range)
        }
        // Se apunta con el eje del cañón: la caída la corrige el jugador con las rayas.
        Reticle::Lines => {
            armament.sight = Some(0.0);
            0.0
        }
    };
    sight.drop += (raised - sight.drop) * ease(14.0);
    // Las dos escalas están en el mismo disco, una enfrente de la otra.
    let dial = SWEEP * sight.range / spec.max_range + if armament.on_coaxial() { 180.0 } else { 0.0 };
    sight.dial += (dial - sight.dial) * ease(10.0);

    if input.fine != Vec2::ZERO {
        let (yaw, pitch) = angles(*eye.forward());
        let pitch = pitch - sight.drop;
        sight.yaw = wrap_angle(yaw + angle_difference(sight.yaw + input.fine.x, yaw).clamp(-LEAD, LEAD));
        sight.pitch = pitch + (sight.pitch - input.fine.y - pitch).clamp(-LEAD, LEAD);
    }
    let slope = hull_slope(place.rotation, sight.yaw);
    sight.slope += (slope - sight.slope) * ease(3.0);
    let (lowest, highest) = tank.0.turret.elevation;
    let base = sight.slope - raised;
    sight.pitch = sight.pitch.clamp(lowest.to_radians() + base, highest.to_radians() + base);
    turret.target = Some(eye.translation + direction(sight.yaw, sight.pitch) * FAR);

    let (mut view, camera, projection) = camera.into_inner();
    *view = eye;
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
        lens.fov = 2.0 * half_height(spec, size).atan();
    }
}

/// Lado del cuadrado que ocupa el campo de visión, en puntos.
fn field(screen: Vec2) -> f32 {
    screen.min_element() * FIELD
}

/// Tangente de la mitad del ángulo vertical de la cámara, para que el círculo abarque el campo real de la mira.
fn half_height(spec: &SightSpec, screen: Vec2) -> f32 {
    (spec.field.to_radians() / 2.0).tan() * screen.y / field(screen)
}

/// Por la mira se ve lejos: las sombras tienen que llegar hasta ahí. Y al cambiar de vista no sirve la imagen anterior.
fn adapt_view(
    sight: Res<Sight>,
    mut was: Local<bool>,
    mut shadows: Query<&mut CascadeShadowConfig>,
    mut smoothing: Query<&mut TemporalAntiAliasing>,
) {
    if std::mem::replace(&mut *was, sight.active) == sight.active {
        return;
    }
    shadows.iter_mut().for_each(|mut shadows| *shadows = sun_shadows(sight.active));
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
    Plate,
    Marks,
    Pointer,
    /// Retícula de rayas: abarca todo el campo.
    Lines,
    Reading,
}

#[derive(Component)]
struct ReticleImage;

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
            glass.spawn((Glass::Marks, image("marks"), free.clone()));
            glass.spawn((Glass::Lines, image("lines"), free.clone()));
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
    let scale = center.y / half_height(spec, screen);
    let marks = scale * (MARKS_SPAN * std::f32::consts::TAU / 6400.0).tan();
    for (part, mut node, mut turn, text) in &mut parts {
        let own = match part {
            Glass::Plate | Glass::Marks | Glass::Pointer => spec.reticle == Reticle::Dial,
            Glass::Lines => spec.reticle == Reticle::Lines,
            Glass::Tube | Glass::Reading => true,
        };
        node.display = if own { Display::Flex } else { Display::None };
        let (middle, size) = match part {
            Glass::Tube | Glass::Lines => (center, Vec2::splat(side)),
            Glass::Plate => {
                turn.rotation = Rot2::degrees(-sight.dial);
                (center, Vec2::splat(side))
            }
            Glass::Marks => (center + Vec2::Y * scale * sight.drop.tan(), Vec2::splat(marks)),
            Glass::Pointer => (center - Vec2::Y * side * 0.45, Vec2::new(side * 0.024, side * 0.09)),
            Glass::Reading => {
                if let Some(mut text) = text {
                    text.set_if_neq(Text(match spec.reticle {
                        Reticle::Dial => format!("{}\n{:.0} m", lang.of(("Range", "Distancia")), sight.range),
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
