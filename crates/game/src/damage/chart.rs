//! Recuadro de averías: cuando dañan al jugador, su tanque visto desde arriba con cada parte pintada según cómo quedó. Gris, sana; de
//! amarillo a naranja, dañada; roja, inutilizada. Un anillo marca dónde fue el golpe.
//!
//! Es un esquema: la torreta mira siempre hacia adelante, aunque esté girada. Como el recuadro de impactos (`hitcam`), es una escena
//! aparte que solo trabaja mientras se ve.

use armor::{Kind, Mount, Part, Side, Verdict};
use bevy::{
    camera::{ImageRenderTarget, RenderTarget, ScalingMode, visibility::RenderLayers},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    light::NotShadowCaster,
    prelude::*,
    render::render_resource::TextureFormat,
};

use super::{
    Damage, Dying,
    crash::Crash,
    describe,
    hitcam::{GHOST, XrayMaterial, hurt_lines, piece, shape, tint},
    marks::Mark,
};
use crate::{
    camera::CameraSet,
    controls::Player,
    lang::Lang,
    tank::Simplified,
    vehicle::{Tank, Turret},
    weapons::Impact,
};

/// Capa de dibujo propia.
const LAYER: usize = 8;
/// Tamaño de la imagen, en puntos de pantalla. Se dibuja al doble.
const SIZE: Vec2 = Vec2::new(230.0, 224.0);
/// Segundos a la vista después del último daño, y lo que tarda en desvanecerse.
const HOLD: f32 = 5.0;
const FADE: f32 = 0.6;
/// Segundos que titila lo que se acaba de dañar, y veces por segundo.
const BLINK: f32 = 1.6;
const BEAT: f32 = 2.5;
/// Metros que sobran adelante y atrás del tanque.
const MARGIN: f32 = 0.5;
/// Los cuadros de ensayo del arranque, como en `hitcam`.
const REHEARSAL: u32 = 90;
/// Renglones de daño, como mucho.
const LINES: usize = 4;
/// Lo más chico que se dibuja algo de afuera, en metros: una mira real mide unos pocos puntos.
const SMALLEST: f32 = 0.42;

pub struct ChartPlugin;

impl Plugin for ChartPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Chart>().add_systems(Startup, setup).add_systems(Update, (watch, play).chain().after(CameraSet));
    }
}

#[derive(Resource, Default)]
struct Chart {
    tank: Option<Entity>,
    /// Estado de cada pieza en el cuadro anterior, y antes del primer daño que se muestra.
    last: Vec<f32>,
    before: Vec<f32>,
    /// Cada pieza: su color, y los segundos desde que la dañaron.
    paint: Vec<(Handle<XrayMaterial>, f32)>,
    /// Segundos desde el último daño. `None` si no se muestra nada.
    age: Option<f32>,
    /// Qué fue lo último, y dónde, en los ejes del tanque.
    cause: String,
    blows: Vec<Vec3>,
    rehearsed: u32,
}

/// Todo lo que hay en la escena del recuadro.
#[derive(Component)]
struct Prop;
/// Anillo que marca un golpe.
#[derive(Component)]
struct Ring;
#[derive(Component)]
struct Lens;
#[derive(Component)]
struct Frame;
#[derive(Component)]
struct Picture;
/// Renglón de texto; el 0 es el título.
#[derive(Component)]
struct Line(usize, Color);

#[derive(Resource)]
struct Kit {
    ring: Handle<Mesh>,
    ghost: Handle<XrayMaterial>,
    blow: Handle<XrayMaterial>,
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<XrayMaterial>>,
) {
    let pixels = (SIZE * 2.0).as_uvec2();
    let image = images.add(Image::new_target_texture(pixels.x, pixels.y, TextureFormat::Rgba8UnormSrgb, None));
    commands.spawn((
        Name::new("Cámara de las averías"),
        Lens,
        Camera3d::default(),
        Camera { order: -2, clear_color: ClearColorConfig::Custom(Color::srgba(0.045, 0.06, 0.07, 0.80)), ..default() },
        RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 }),
        Projection::Orthographic(OrthographicProjection::default_3d()),
        Tonemapping::None,
        DebandDither::Disabled,
        Msaa::Sample4,
        RenderLayers::layer(LAYER),
        Transform::default(),
    ));
    let kit = Kit {
        ring: meshes.add(Torus::new(0.86, 1.0).mesh().minor_resolution(6).major_resolution(40)),
        ghost: materials.add(XrayMaterial::new(LinearRgba { alpha: 0.75, ..GHOST }, 0.82, false)),
        blow: materials.add(XrayMaterial::new(LinearRgba::new(1.0, 0.9, 0.7, 1.0), 0.0, true)),
    };
    let solid = materials.add(XrayMaterial::new(tint(1.0), 0.0, false));
    for (i, material) in [&kit.ghost, &kit.blow, &solid].into_iter().enumerate() {
        prop(&mut commands, kit.ring.clone(), material.clone(), Transform::from_xyz(i as f32, 0.0, 0.0));
    }
    commands.insert_resource(kit);

    let row = |i: usize| {
        let color = if i == 0 { Color::srgba(1.0, 0.86, 0.50, 1.0) } else { Color::srgba(0.93, 0.95, 0.96, 1.0) };
        (
            Line(i, color),
            Text::default(),
            TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(if i == 0 { 13.5 } else { 12.5 })),
            TextColor(color),
            Node { display: Display::None, ..default() },
        )
    };
    commands
        .spawn((
            Name::new("Recuadro de averías"),
            Frame,
            GlobalZIndex(1),
            Node {
                position_type: PositionType::Absolute,
                top: px(12),
                left: px(12),
                width: px(SIZE.x + 2.0),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(4)),
                overflow: Overflow::clip(),
                ..default()
            },
            BorderColor::DEFAULT,
            BackgroundColor::DEFAULT,
            Visibility::Hidden,
        ))
        .with_children(|frame| {
            frame.spawn((Picture, ImageNode::new(image), Node { width: px(SIZE.x), height: px(SIZE.y), ..default() }));
            frame
                .spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    padding: UiRect::axes(px(10), px(7)),
                    ..default()
                })
                .with_children(|lines| (0..=LINES).for_each(|i| _ = lines.spawn(row(i))));
        });
}

fn prop(commands: &mut Commands, mesh: Handle<Mesh>, material: Handle<XrayMaterial>, place: Transform) -> Entity {
    commands.spawn((Prop, Mesh3d(mesh), MeshMaterial3d(material), place, RenderLayers::layer(LAYER), NotShadowCaster)).id()
}

/// Se da cuenta de que algo del tanque quedó peor, sea por un tiro, un choque o lo que fuere, y arma la escena.
#[expect(clippy::too_many_arguments, clippy::type_complexity, reason = "sistema de Bevy")]
fn watch(
    mut commands: Commands,
    mut impacts: MessageReader<Impact>,
    mut crashes: MessageReader<Crash>,
    mut chart: ResMut<Chart>,
    kit: Res<Kit>,
    lang: Res<Lang>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<XrayMaterial>>,
    mut lens: Single<(&mut Transform, &mut Projection), With<Lens>>,
    player: Query<(Entity, &Damage, &Tank, &Turret, &GlobalTransform, Has<Dying>), With<Player>>,
    children: Query<&Children>,
    parts: Query<(&Mesh3d, &GlobalTransform), (Without<Mark>, Without<Simplified>)>,
    light: Query<&Mesh3d, With<Simplified>>,
    names: Query<(&Name, Option<&ChildOf>)>,
    props: Query<Entity, With<Prop>>,
    mut lines: Query<(&Line, &mut Text, &mut Node)>,
) {
    let chart = &mut *chart;
    let Ok((tank, damage, Tank(spec), turret, place, dying)) = player.single() else {
        chart.age = None;
        return;
    };
    let now: Vec<f32> = damage.condition.health.iter().map(|&health| health as f32).collect();
    if chart.tank != Some(tank) {
        // Partida nueva: lo que ya traía gastado no es noticia.
        *chart = Chart { tank: Some(tank), last: now.clone(), rehearsed: chart.rehearsed, ..default() };
    }
    let inverse = place.affine().inverse();
    let pivot = Vec3::from(spec.turret.pivot);
    let straighten = Quat::from_rotation_y(-turret.yaw);
    let mut blows = Vec::new();
    for impact in impacts.read().filter(|impact| impact.target == Some(tank)) {
        let Some(report) = &impact.report else { continue };
        let point = inverse.transform_point3(impact.point);
        let turning = report.plate.contains("torreta") || report.plate.contains("mantelete") || report.plate.contains("cañón");
        blows.push(if turning { pivot + straighten * (point - pivot) } else { point });
        chart.cause = describe(report, *lang);
        if report.verdict == Verdict::Penetrated && report.running_gear {
            chart.cause = lang.of(("Hit in the running gear", "Impacto en el tren de rodaje")).into();
        }
    }
    for crash in crashes.read().filter(|crash| crash.tank == tank) {
        blows.extend(crash.points.iter().take(4));
        chart.cause = lang.of(("Crash", "Choque")).into();
    }

    let worse: Vec<bool> = now.iter().zip(&chart.last).map(|(now, last)| last - now > 0.005).collect();
    let last = std::mem::replace(&mut chart.last, now.clone());
    if dying {
        chart.age = None;
        return;
    }
    if worse.contains(&true) {
        if chart.age.is_none_or(|age| age > HOLD) {
            props.iter().for_each(|entity| commands.entity(entity).despawn());
            chart.before = last;
            chart.blows.clear();
            chart.paint =
                now.iter().map(|&health| (materials.add(XrayMaterial::new(tint(health), 0.0, false)), f32::INFINITY)).collect();
            let components = &damage.armor.components;
            let index = |kind: Kind, exposed: bool| {
                components.iter().position(|part| part.kind == kind && part.exposed == exposed).map(|i| chart.paint[i].0.clone())
            };
            for entity in children.iter_descendants(tank) {
                let (Ok((mesh, at)), Some((part, side))) = (parts.get(entity), piece(entity, &names)) else { continue };
                let material = match part {
                    // Tapadas por la oruga: desde arriba solo confunden.
                    Part::Wheel => continue,
                    Part::Track => index(Kind::Track(side.unwrap_or(Side::Left)), true),
                    Part::Gun => index(Kind::Gun, true),
                    Part::Hull | Part::Turret => None,
                };
                let simple = children.get(entity).ok().and_then(|list| list.iter().find_map(|child| light.get(child).ok()));
                let mut pose = Transform::from_matrix(Mat4::from(inverse * at.affine()));
                if matches!(part, Part::Turret | Part::Gun) {
                    pose.rotate_around(pivot, straighten);
                }
                prop(&mut commands, simple.unwrap_or(mesh).0.clone(), material.unwrap_or(kit.ghost.clone()), pose);
            }
            for (part, (material, _)) in components.iter().zip(&chart.paint) {
                // Las orugas y el tubo ya son las piezas del modelo.
                if part.exposed && matches!(part.kind, Kind::Track(_) | Kind::Gun) {
                    continue;
                }
                let mut at = Vec3::new(part.center.0 as f32, part.center.1 as f32, part.center.2 as f32);
                if part.mount == Mount::Turret {
                    at += pivot;
                }
                let (width, length) = (part.size.0 as f32, part.size.2 as f32);
                let grown = |size: f32| if part.exposed { (SMALLEST / size).max(1.0) } else { 1.0 };
                let place = Transform::from_translation(at).with_scale(Vec3::new(grown(width), 1.0, grown(length)));
                prop(&mut commands, meshes.add(shape(part)), material.clone(), place);
            }
            // Entra el tanque entero, desde la boca del cañón hasta la cola.
            let gun = &spec.turret;
            let nose = (gun.pivot.2 + gun.gun_pivot.2 - gun.barrel.1).min(-spec.length() / 2.0);
            let tail = spec.length() / 2.0;
            *lens.0 = Transform::from_xyz(0.0, 60.0, (nose + tail) / 2.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
            *lens.1 = Projection::Orthographic(OrthographicProjection {
                scaling_mode: ScalingMode::FixedVertical { viewport_height: tail - nose + 2.0 * MARGIN },
                far: 100.0,
                ..OrthographicProjection::default_3d()
            });
        }
        chart.age = Some(0.0);
        for ((_, since), _) in chart.paint.iter_mut().zip(&worse).filter(|(_, worse)| **worse) {
            *since = 0.0;
        }
        for at in blows {
            // Los de una ráfaga caen casi en el mismo lugar.
            if chart.blows.iter().all(|blow| blow.distance(at) > 0.4) {
                chart.blows.push(at);
                let place = Transform::from_translation(at.with_y(8.0)).with_scale(Vec3::ZERO);
                let ring = prop(&mut commands, kit.ring.clone(), kit.blow.clone(), place);
                commands.entity(ring).insert(Ring);
            }
        }
        let texts = hurt_lines(&damage.armor, &chart.before, &now, LINES, *lang);
        for (line, mut text, mut node) in &mut lines {
            let wanted = if line.0 == 0 { Some(&chart.cause) } else { texts.get(line.0 - 1) };
            let wanted = wanted.cloned().unwrap_or_default();
            node.display = if wanted.is_empty() { Display::None } else { Display::Flex };
            text.0 = wanted;
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn play(
    mut commands: Commands,
    time: Res<Time>,
    mut chart: ResMut<Chart>,
    mut camera: Single<&mut Camera, With<Lens>>,
    frame: Single<(&mut Visibility, &mut BorderColor, &mut BackgroundColor), With<Frame>>,
    mut picture: Single<&mut ImageNode, With<Picture>>,
    mut lines: Query<(&Line, &mut TextColor)>,
    mut rings: Query<&mut Transform, With<Ring>>,
    mut materials: ResMut<Assets<XrayMaterial>>,
    props: Query<Entity, With<Prop>>,
) {
    let chart = &mut *chart;
    let dt = time.delta_secs();
    chart.rehearsed = chart.rehearsed.saturating_add(1);
    chart.age = chart.age.map(|age| age + dt).filter(|&age| age < HOLD + FADE);
    let alpha = chart.age.map_or(0.0, |age| 1.0 - ((age - HOLD) / FADE).clamp(0.0, 1.0));
    let wanted = alpha > 0.0 || chart.rehearsed < REHEARSAL;
    if camera.is_active != wanted {
        camera.is_active = wanted;
        if !wanted {
            props.iter().for_each(|entity| commands.entity(entity).despawn());
        }
    }
    let (mut visibility, mut border, mut back) = frame.into_inner();
    visibility.set_if_neq(if alpha > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
    let Some(age) = chart.age else { return };
    border.set_all(Color::srgba(1.0, 0.42, 0.25, 0.65 * alpha));
    back.0 = Color::srgba(0.03, 0.04, 0.045, 0.72 * alpha);
    picture.color = Color::WHITE.with_alpha(alpha);
    for (line, mut color) in &mut lines {
        color.0 = line.1.with_alpha(alpha);
    }
    for ((material, since), &health) in chart.paint.iter_mut().zip(&chart.last) {
        *since += dt;
        let glow = if *since < BLINK { 0.45 + 0.9 * (*since * BEAT * std::f32::consts::PI).cos().abs() } else { 1.0 };
        if let Some(mut material) = materials.get_mut(&*material) {
            material.look.color = tint(health) * glow;
        }
    }
    // El anillo se cierra sobre el golpe y late.
    let size = 0.38 + 1.1 * (1.0 - age / 0.35).max(0.0) + 0.05 * (age * 9.0).sin();
    for mut ring in &mut rings {
        ring.scale = Vec3::new(size, 0.2, size);
    }
}
