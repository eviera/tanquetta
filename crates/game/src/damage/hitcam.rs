//! Recuadro de impactos: cuando un tiro del jugador perfora, muestra el tanque enemigo en rayos X, por dónde entró el proyectil,
//! hasta dónde llegaron las esquirlas y qué dañaron.
//!
//! Es una escena aparte, con su propia cámara y en su propia capa. Solo trabaja mientras el recuadro está a la vista.

use armor::{Armor, Component as Module, Kind, Mount, Part, Side};
use bevy::{
    camera::{ImageRenderTarget, RenderTarget, visibility::RenderLayers},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    light::NotShadowCaster,
    mesh::{CapsuleUvProfile, MeshVertexBufferLayoutRef},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, CompareFunction, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureFormat,
    },
    shader::ShaderRef,
};

use super::{Damage, Pierced, marks::Mark, part_of};
use crate::{
    camera::CameraSet,
    controls::Player,
    lang::Lang,
    tank::Simplified,
    vehicle::{Tank, Turret},
    world::Restart,
};

/// Capa de dibujo propia: la cámara del juego no la ve.
const LAYER: usize = 7;
/// Tamaño de la imagen, en puntos de pantalla. Se dibuja al doble, para que se vea nítida.
const SIZE: Vec2 = Vec2::new(280.0, 178.0);
/// Segundos a la vista después del último impacto, y lo que tarda en desvanecerse.
const HOLD: f32 = 5.0;
const FADE: f32 = 0.6;
/// Momentos de la animación, en segundos: el proyectil llega a la chapa, y las esquirlas al final de su recorrido.
const ENTRY: f32 = 0.30;
const SPREAD: f32 = 0.65;
/// Desde qué distancia se ve venir el proyectil, en metros.
const APPROACH: f32 = 3.2;
/// Cuadros que trabaja al arrancar, fuera de la vista: así la placa de video ya tiene todo listo y el primer impacto no traba.
const REHEARSAL: u32 = 90;
/// Renglones de daño, como mucho.
const LINES: usize = 4;

pub(super) const GHOST: LinearRgba = LinearRgba::new(0.42, 0.62, 0.72, 0.42);
const ENTRY_COLOR: LinearRgba = LinearRgba::new(1.0, 0.80, 0.35, 1.0);
const SPLINTER_COLOR: LinearRgba = LinearRgba::new(1.0, 0.42, 0.10, 0.75);

pub struct HitcamPlugin;

impl Plugin for HitcamPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<XrayMaterial>::default())
            .init_resource::<Show>()
            .add_systems(Startup, setup)
            .add_systems(Update, (clear, stage, play).chain().after(CameraSet));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(XrayKey)]
pub(super) struct XrayMaterial {
    #[uniform(0)]
    pub look: XrayLook,
    /// Se ve aunque haya algo adelante.
    overlay: bool,
}

#[derive(ShaderType, Clone)]
pub(super) struct XrayLook {
    pub color: LinearRgba,
    hollow: f32,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct XrayKey {
    overlay: bool,
}

impl From<&XrayMaterial> for XrayKey {
    fn from(material: &XrayMaterial) -> Self {
        Self { overlay: material.overlay }
    }
}

impl XrayMaterial {
    pub fn new(color: LinearRgba, hollow: f32, overlay: bool) -> Self {
        Self { look: XrayLook { color, hollow }, overlay }
    }
}

impl Material for XrayMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/xray.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        if self.overlay || self.look.hollow > 0.0 { AlphaMode::Blend } else { AlphaMode::Opaque }
    }

    /// Los recorridos, por encima del casco transparente.
    fn depth_bias(&self) -> f32 {
        if self.overlay { 1.0e3 } else { 0.0 }
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.overlay
            && let Some(depth) = &mut descriptor.depth_stencil
        {
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

/// Lo que se está mostrando.
#[derive(Resource, Default)]
struct Show {
    tank: Option<Entity>,
    /// Segundos desde el último impacto.
    age: f32,
    /// Hacia dónde mira la cámara y qué punto tiene en el centro.
    yaw: f32,
    focus: Vec3,
    /// Estado de cada pieza antes del primer tiro que se muestra: los renglones suman toda la ráfaga.
    before: Vec<f32>,
    /// Cuadros desde el arranque del juego.
    rehearsed: u32,
}

/// Todo lo que hay en la escena del recuadro.
#[derive(Component)]
struct Prop;

/// Pieza interna, por su lugar en `Armor::components`.
#[derive(Component)]
struct Organ {
    index: usize,
    material: Handle<XrayMaterial>,
    /// Estado dibujado y el que va a tener cuando le lleguen las esquirlas.
    drawn: f32,
    health: f32,
    since: f32,
}

/// Recorrido del proyectil o de una esquirla.
#[derive(Component)]
struct Trace {
    from: Vec3,
    to: Vec3,
    radius: f32,
    /// Segundos desde el impacto: cuándo empieza y cuándo llega.
    start: f32,
    end: f32,
    age: f32,
}

#[derive(Component)]
struct Lens;
#[derive(Component)]
struct Frame;
#[derive(Component)]
struct Picture;
/// Renglón de texto; el 0 es el título.
#[derive(Component)]
struct Line(usize, Color);

/// Lo que se repite entre impactos.
#[derive(Resource)]
struct Kit {
    rod: Handle<Mesh>,
    ball: Handle<Mesh>,
    ghost: Handle<XrayMaterial>,
    path: Handle<XrayMaterial>,
    splinter: Handle<XrayMaterial>,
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
        Name::new("Cámara del recuadro"),
        Lens,
        Camera3d::default(),
        // Antes que la del juego: cuando se dibuja la pantalla, la imagen ya está.
        Camera { order: -1, clear_color: ClearColorConfig::Custom(Color::srgba(0.045, 0.06, 0.07, 0.80)), ..default() },
        RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 }),
        Projection::Perspective(PerspectiveProjection { fov: 28_f32.to_radians(), ..default() }),
        Tonemapping::None,
        DebandDither::Disabled,
        Msaa::Sample4,
        RenderLayers::layer(LAYER),
        Transform::default(),
    ));
    let kit = Kit {
        rod: meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(10)),
        ball: meshes.add(Sphere::new(1.0)),
        ghost: materials.add(XrayMaterial::new(GHOST, 0.90, false)),
        path: materials.add(XrayMaterial::new(ENTRY_COLOR, 0.0, true)),
        splinter: materials.add(XrayMaterial::new(SPLINTER_COLOR, 0.0, true)),
    };
    // Ensayo: una muestra de cada cosa, para que la placa de video prepare todo durante la carga.
    let solid = materials.add(XrayMaterial::new(tint(1.0), 0.0, false));
    for (i, material) in [&kit.ghost, &kit.path, &solid].into_iter().enumerate() {
        prop(&mut commands, kit.ball.clone(), material.clone(), Transform::from_xyz(i as f32, 0.0, 0.0));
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
            Name::new("Recuadro de impactos"),
            Frame,
            Node {
                position_type: PositionType::Absolute,
                top: px(50),
                right: px(12),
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

/// Agrega un objeto a la escena del recuadro.
fn prop(commands: &mut Commands, mesh: Handle<Mesh>, material: Handle<XrayMaterial>, place: Transform) -> Entity {
    commands.spawn((Prop, Mesh3d(mesh), MeshMaterial3d(material), place, RenderLayers::layer(LAYER), NotShadowCaster)).id()
}

/// Color de una pieza según su estado: gris si está sana, de amarillo a naranja si está dañada y rojo si quedó inutilizada.
pub(super) fn tint(health: f32) -> LinearRgba {
    let healthy = Vec3::new(0.36, 0.40, 0.42);
    let (light, serious, lost) = (Vec3::new(1.0, 0.72, 0.08), Vec3::new(1.0, 0.24, 0.02), Vec3::new(0.80, 0.015, 0.015));
    let color = if health >= 0.995 {
        healthy
    } else if health <= 0.0 {
        lost
    } else {
        serious.lerp(light, health)
    };
    LinearRgba::rgb(color.x, color.y, color.z)
}

/// Empezó otra partida: lo que se mostraba ya no existe.
fn clear(mut restarts: MessageReader<Restart>, mut show: ResMut<Show>) {
    if restarts.read().count() > 0 {
        show.tank = None;
    }
}

/// Arma la escena cuando un tiro perfora. Si ya se mostraba ese tanque, le suma el tiro nuevo.
#[expect(clippy::too_many_arguments, clippy::type_complexity, reason = "sistema de Bevy")]
fn stage(
    mut commands: Commands,
    mut pierced: MessageReader<Pierced>,
    mut show: ResMut<Show>,
    kit: Res<Kit>,
    lang: Res<Lang>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<XrayMaterial>>,
    tanks: Query<(&Damage, &Tank, &Turret, &GlobalTransform), Without<Player>>,
    children: Query<&Children>,
    parts: Query<(&Mesh3d, &GlobalTransform), (Without<Mark>, Without<Simplified>)>,
    light: Query<&Mesh3d, With<Simplified>>,
    names: Query<(&Name, Option<&ChildOf>)>,
    props: Query<Entity, With<Prop>>,
    mut organs: Query<&mut Organ>,
    mut lines: Query<(&Line, &mut Text, &mut Node)>,
) {
    let hits: Vec<_> = pierced.read().collect();
    let last = hits.last().map(|hit| hit.tank);
    // Entra un solo tanque: el último que recibió.
    for hit in hits.into_iter().filter(|hit| Some(hit.tank) == last) {
        let Ok((damage, Tank(spec), turret, place)) = tanks.get(hit.tank) else { continue };
        let pivot = Vec3::from(spec.turret.pivot);
        let entry = hit.report.core.map_or(hit.point, |(from, _)| from.as_vec3());
        let fresh = show.tank != Some(hit.tank) || show.age > HOLD;
        if fresh {
            props.iter().for_each(|entity| commands.entity(entity).despawn());
            let inverse = place.affine().inverse();
            for entity in children.iter_descendants(hit.tank) {
                let Ok((mesh, at)) = parts.get(entity) else { continue };
                if piece(entity, &names).is_none() {
                    continue;
                }
                // De la versión liviana sobra detalle para un recuadro chico.
                let simple = children.get(entity).ok().and_then(|list| list.iter().find_map(|child| light.get(child).ok()));
                let pose = Transform::from_matrix(Mat4::from(inverse * at.affine()));
                prop(&mut commands, simple.unwrap_or(mesh).0.clone(), kit.ghost.clone(), pose);
            }
            for (index, module) in damage.armor.components.iter().enumerate().filter(|(_, module)| !module.exposed) {
                let health = hit.before[index];
                let material = materials.add(XrayMaterial::new(tint(health), 0.0, false));
                let at = Transform::from_translation(Vec3::new(
                    module.center.0 as f32,
                    module.center.1 as f32,
                    module.center.2 as f32,
                ));
                let at = match module.mount {
                    Mount::Hull => at,
                    Mount::Turret => Transform::from_translation(pivot).with_rotation(Quat::from_rotation_y(turret.yaw)) * at,
                };
                let organ = Organ { index, material: material.clone(), drawn: health, health, since: 0.0 };
                let entity = prop(&mut commands, meshes.add(shape(module)), material, at);
                commands.entity(entity).insert(organ);
            }
            // Desde el lado del que vino el tiro, un poco de costado y desde arriba.
            show.yaw = (-hit.direction.x).atan2(-hit.direction.z) + 0.65;
            show.focus = Vec3::new(0.0, 1.35, 0.0).lerp(entry, 0.35);
            show.before.clone_from(&hit.before);
        }
        show.tank = Some(hit.tank);
        show.age = 0.0;

        let mut trace = |from: Vec3, to: Vec3, radius: f32, start: f32, end: f32, material: &Handle<XrayMaterial>| {
            let entity = prop(&mut commands, kit.rod.clone(), material.clone(), Transform::from_scale(Vec3::ZERO));
            commands.entity(entity).insert(Trace { from, to, radius, start, end, age: 0.0 });
        };
        trace(entry - hit.direction * APPROACH, entry, 0.017, 0.0, ENTRY, &kit.path);
        if let Some((from, to)) = hit.report.core {
            trace(from.as_vec3(), to.as_vec3(), 0.017, ENTRY, SPREAD - 0.1, &kit.path);
        }
        for (from, to) in &hit.report.splinters {
            trace(from.as_vec3(), to.as_vec3(), 0.009, ENTRY, SPREAD, &kit.splinter);
        }
        prop(
            &mut commands,
            kit.ball.clone(),
            kit.path.clone(),
            Transform::from_translation(entry).with_scale(Vec3::splat(0.055)),
        );

        // Las piezas recién creadas ya nacen con el estado anterior; acá se les avisa el nuevo.
        for mut organ in &mut organs {
            organ.health = hit.after[organ.index];
            organ.since = 0.0;
        }
        let after = hit.after.clone();
        commands.queue(move |world: &mut World| {
            let mut organs = world.query::<&mut Organ>();
            for mut organ in organs.iter_mut(world) {
                organ.health = after[organ.index];
            }
        });

        let texts = summary(&damage.armor, hit, &show.before, *lang);
        for (line, mut text, mut node) in &mut lines {
            let wanted = texts.get(line.0).cloned().unwrap_or_default();
            node.display = if wanted.is_empty() { Display::None } else { Display::Flex };
            text.0 = wanted;
        }
    }
}

/// De qué pieza del tanque es parte. `None` si es una luz, una marca u otra cosa que lleve encima.
pub(super) fn piece(mut entity: Entity, names: &Query<(&Name, Option<&ChildOf>)>) -> Option<(Part, Option<Side>)> {
    loop {
        let (name, parent) = names.get(entity).ok()?;
        if let Some(part) = part_of(name) {
            return Some(part);
        }
        entity = parent?.0;
    }
}

/// Título y renglones: qué chapa pasó y qué rompió adentro.
fn summary(armor: &Armor, hit: &Pierced, before: &[f32], lang: Lang) -> Vec<String> {
    let report = &hit.report;
    let (pierced, away) = lang.of((("Penetrated", "at"), ("Perforó", "a")));
    let plate = lang.part(&report.plate);
    let mut lines = vec![format!("{pierced}: {plate}, {:.0} mm, {away} {:.0} m", report.thickness, hit.travelled)];
    if let Some(ending) = hit.ending {
        lines.push(ending.into());
    }
    let hurt = hurt_lines(armor, before, &hit.after, LINES + 1 - lines.len(), lang);
    if hurt.is_empty() && hit.ending.is_none() {
        lines.push(lang.of(("Hit nothing vital", "No alcanzó nada importante")).into());
    }
    lines.extend(hurt);
    lines
}

/// Un renglón por cada pieza que quedó peor, de la que más perdió a la que menos.
pub(super) fn hurt_lines(armor: &Armor, before: &[f32], after: &[f32], room: usize, lang: Lang) -> Vec<String> {
    let mut hurt: Vec<(f32, usize)> = (0..armor.components.len()).map(|i| (before[i] - after[i], i)).collect();
    hurt.retain(|&(lost, _)| lost > 0.005);
    hurt.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Si no entran todas, el último renglón cuenta las que faltan.
    let shown = if hurt.len() > room { room - 1 } else { hurt.len() };
    let mut lines: Vec<String> = Vec::new();
    lines.extend(hurt[..shown].iter().map(|&(_, i)| {
        let (module, health) = (&armor.components[i], after[i]);
        let mut name = lang.part(&module.name).to_string();
        if let Some(first) = name.get(..1) {
            name = first.to_uppercase() + &name[1..];
        }
        let left = (health * 100.0).ceil();
        let state = match (module.kind, health <= 0.0) {
            (Kind::Crew, true) => lang.of(("casualty", "baja")).into(),
            (Kind::Crew, false) => lang.of(("wounded", "herido")).into(),
            (Kind::Ammo, true) => lang.of(("destroyed", "destruida")).into(),
            (_, true) => lang.of(("out of action", "fuera de servicio")).into(),
            (_, false) => lang.of((format!("at {left:.0}%"), format!("al {left:.0} %"))),
        };
        format!("{name}: {state}")
    }));
    if hurt.len() > shown {
        let rest = hurt.len() - shown;
        lines.push(lang.of((format!("and {rest} more"), format!("y {rest} más"))));
    }
    lines
}

#[expect(clippy::too_many_arguments, clippy::type_complexity, reason = "sistema de Bevy")]
fn play(
    mut commands: Commands,
    time: Res<Time>,
    mut show: ResMut<Show>,
    lens: Single<(&mut Transform, &mut Camera), (With<Lens>, Without<Trace>)>,
    frame: Single<(&mut Visibility, &mut BorderColor, &mut BackgroundColor), With<Frame>>,
    mut picture: Single<&mut ImageNode, With<Picture>>,
    mut lines: Query<(&Line, &mut TextColor)>,
    mut traces: Query<(&mut Trace, &mut Transform), Without<Lens>>,
    mut organs: Query<&mut Organ>,
    mut materials: ResMut<Assets<XrayMaterial>>,
    props: Query<Entity, With<Prop>>,
) {
    let dt = time.delta_secs();
    show.rehearsed = show.rehearsed.saturating_add(1);
    show.age += dt;
    let (mut view, mut camera) = lens.into_inner();
    let (mut visibility, mut border, mut back) = frame.into_inner();
    let alpha = if show.tank.is_some() { 1.0 - ((show.age - HOLD) / FADE).clamp(0.0, 1.0) } else { 0.0 };
    let wanted = alpha > 0.0 || show.rehearsed < REHEARSAL;
    if camera.is_active != wanted {
        camera.is_active = wanted;
        if !wanted {
            props.iter().for_each(|entity| commands.entity(entity).despawn());
            show.tank = None;
        }
    }
    visibility.set_if_neq(if alpha > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
    if !wanted {
        return;
    }
    border.set_all(Color::srgba(1.0, 0.86, 0.50, 0.55 * alpha));
    back.0 = Color::srgba(0.03, 0.04, 0.045, 0.72 * alpha);
    picture.color = Color::WHITE.with_alpha(alpha);
    for (line, mut color) in &mut lines {
        color.0 = line.1.with_alpha(alpha);
    }

    // Gira apenas, para que se note el volumen.
    let turn = Quat::from_euler(EulerRot::YXZ, show.yaw + 0.05 * show.age, -0.42, 0.0);
    *view = Transform::from_translation(show.focus + turn * Vec3::Z * 9.6).with_rotation(turn);

    for (mut trace, mut place) in &mut traces {
        trace.age += dt;
        let gone = ((trace.age - trace.start) / (trace.end - trace.start)).clamp(0.0, 1.0);
        let head = trace.from.lerp(trace.to, gone);
        let way = trace.to - trace.from;
        // Los tiros anteriores de la misma ráfaga quedan más finos.
        let radius = trace.radius * if trace.age > 1.5 { 0.6 } else { 1.0 };
        *place = Transform {
            translation: (trace.from + head) / 2.0,
            rotation: Quat::from_rotation_arc(Vec3::Y, way.normalize_or(Vec3::Y)),
            scale: Vec3::new(radius, way.length() * gone, radius) * if gone > 0.0 { 1.0 } else { 0.0 },
        };
    }
    for mut organ in &mut organs {
        organ.since += dt;
        // Cambian de color cuando les llega el tiro, con un destello.
        if organ.since < ENTRY + 0.12 || organ.drawn == organ.health && organ.since > SPREAD + 1.0 {
            continue;
        }
        let flash = if organ.drawn != organ.health || organ.since < SPREAD + 0.6 && organ.health < 1.0 {
            1.0 + 1.2 * (1.0 - (organ.since - ENTRY - 0.12) / 0.7).clamp(0.0, 1.0)
        } else {
            1.0
        };
        organ.drawn = organ.health;
        if let Some(mut material) = materials.get_mut(&organ.material) {
            material.look.color = tint(organ.health) * flash;
        }
    }
}

/// Forma reconocible de cada pieza interna, dentro de la caja que ocupa en los cálculos.
pub(super) fn shape(module: &Module) -> Mesh {
    let size = Vec3::new(module.size.0 as f32, module.size.1 as f32, module.size.2 as f32);
    let half = size / 2.0;
    let tube = |radius: f32, length: f32| Cylinder::new(radius, length).mesh().resolution(14).build();
    let block = |size: Vec3| Mesh::from(Cuboid::from_size(size));
    let along_z = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let along_x = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let limb = |radius: f32, from: Vec3, to: Vec3| {
        let way = to - from;
        Capsule3d::new(radius, way.length())
            .mesh()
            .longitudes(12)
            .latitudes(6)
            .uv_profile(CapsuleUvProfile::Fixed)
            .build()
            .rotated_by(Quat::from_rotation_arc(Vec3::Y, way.normalize_or(Vec3::Y)))
            .translated_by((from + to) / 2.0)
    };
    match module.kind {
        // Sentado, mirando hacia adelante.
        Kind::Crew => {
            let at = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * half;
            let mut body = limb(0.36 * half.x + 0.05, at(0.0, -0.15, 0.25), at(0.0, 0.32, 0.20));
            let head = Sphere::new(0.105).mesh().ico(2).expect("esfera chica").translated_by(at(0.0, 0.78, 0.10));
            let mut parts = vec![head];
            for side in [-1.0, 1.0] {
                parts.push(limb(0.075, at(0.42 * side, -0.32, 0.20), at(0.45 * side, -0.26, -0.75)));
                parts.push(limb(0.06, at(0.45 * side, -0.28, -0.78), at(0.45 * side, -0.88, -0.70)));
                parts.push(limb(0.05, at(0.80 * side, 0.30, 0.15), at(0.70 * side, -0.02, -0.65)));
            }
            join(&mut body, parts);
            body
        }
        // Proyectiles acostados, uno al lado del otro.
        Kind::Ammo => {
            let count = (size / Vec3::new(0.125, 0.125, 0.68)).round().max(Vec3::ONE);
            let step = size / count;
            let radius = 0.42 * step.x.min(step.y);
            let mut rounds = Vec::new();
            for i in 0..(count.x * count.y * count.z) as u32 {
                let (nx, ny) = (count.x as u32, count.y as u32);
                let cell = Vec3::new((i % nx) as f32, (i / nx % ny) as f32, (i / nx / ny) as f32) + 0.5;
                let center = cell * step - half;
                let (case, tip) = (0.62 * step.z, 0.30 * step.z);
                rounds.push(tube(radius, case).rotated_by(along_z).translated_by(center + Vec3::Z * 0.17 * step.z));
                let nose = Cone::new(radius * 0.85, tip).mesh().resolution(12).build();
                rounds.push(nose.rotated_by(along_z.inverse()).translated_by(center - Vec3::Z * 0.29 * step.z));
            }
            let mut first = rounds.remove(0);
            join(&mut first, rounds);
            first
        }
        // La rejilla, con sus listones.
        Kind::Engine if module.exposed => {
            let slat = Vec3::new(size.x, size.y, size.z / 11.0);
            let mut slats = (0..6).map(|i| block(slat).translated_by(Vec3::Z * (2 * i - 5) as f32 * slat.z)).collect::<Vec<_>>();
            let mut grille = slats.remove(0);
            join(&mut grille, slats);
            grille
        }
        // Radial, con sus nueve cilindros.
        Kind::Engine => {
            let radius = half.x.min(half.y);
            let mut core = tube(0.45 * radius, 0.75 * size.z).rotated_by(along_z);
            let cylinders = (0..9).map(|i| {
                let turn = Quat::from_rotation_z(i as f32 / 9.0 * std::f32::consts::TAU);
                tube(0.17 * radius, 0.52 * radius).rotated_by(turn).translated_by(turn * Vec3::Y * 0.70 * radius)
            });
            join(&mut core, cylinders.collect());
            join(&mut core, vec![tube(0.75 * radius, 0.12 * size.z).rotated_by(along_z).translated_by(Vec3::Z * 0.32 * size.z)]);
            core
        }
        Kind::Transmission => {
            let mut case = tube(0.9 * half.y.min(half.z), 0.62 * size.x).rotated_by(along_x);
            join(&mut case, vec![tube(0.35 * half.y, size.x).rotated_by(along_x)]);
            case
        }
        Kind::Gun => {
            let mut breech = block(size * Vec3::new(0.85, 0.85, 0.45)).translated_by(Vec3::Z * 0.20 * size.z);
            join(&mut breech, vec![tube(0.32 * half.x + 0.03, size.z).rotated_by(along_z)]);
            breech
        }
        Kind::TurretRing => Torus::new(half.x - 0.05, half.x).mesh().minor_resolution(8).major_resolution(48).build(),
        Kind::Fuel => block(size * Vec3::new(0.9, 0.9, 0.95)),
        _ => block(size),
    }
}

fn join(mesh: &mut Mesh, parts: Vec<Mesh>) {
    for part in &parts {
        mesh.merge(part).expect("las formas simples tienen los mismos datos");
    }
}

#[cfg(test)]
mod tests {
    use armor::{Hit, Penetrator, Verdict, strike};
    use bevy::{camera::primitives::MeshAabb, math::DVec3};

    use super::*;

    #[test]
    fn every_module_has_a_shape_inside_its_box() {
        for module in &Armor::sherman().components {
            let mesh = shape(module);
            let bounds = mesh.get_aabb().expect("la forma tiene vértices");
            let half = Vec3::new(module.size.0 as f32, module.size.1 as f32, module.size.2 as f32) / 2.0;
            let reach = Vec3::from(bounds.center).abs() + Vec3::from(bounds.half_extents);
            assert!((reach - half).max_element() < 0.06, "{}: {reach} en {half}", module.name);
        }
    }

    #[test]
    fn the_text_adds_up_the_burst_and_never_overflows() {
        let armor = Armor::sherman();
        let turret = armor::Turret { pivot: DVec3::new(0.0, 1.9, 0.0), yaw: 0.0 };
        let hit = Hit {
            part: Part::Hull,
            side: None,
            point: DVec3::new(1.3, 1.4, -0.3),
            direction: DVec3::NEG_X,
            normal: DVec3::X,
            speed: 1000.0,
            turret,
        };
        let weapon = ballistics::Weapon::kwk_30();
        let round = weapon.round("Pzgr. 40").expect("munición");
        let report = strike(&armor, &Penetrator::new(round), &hit, &mut || 0.5);
        assert_eq!(report.verdict, Verdict::Penetrated);
        let whole = vec![1.0; armor.components.len()];
        let mut after = whole.clone();
        after[5] = 0.4;
        after[6] = 0.0;
        let mut pierced = Pierced {
            tank: Entity::PLACEHOLDER,
            report,
            point: Vec3::ZERO,
            direction: Vec3::NEG_X,
            travelled: 120.0,
            // El último tiro no agregó nada: igual se cuenta lo de los anteriores.
            before: after.clone(),
            after,
            ending: None,
        };
        let lines = summary(&armor, &pierced, &whole, Lang::English);
        assert_eq!(lines, ["Penetrated: side, 38 mm, at 120 m", "Right ammo rack: destroyed", "Left ammo rack: at 40%"]);
        let lines = summary(&armor, &pierced, &whole, Lang::Spanish);
        assert_eq!(lines, ["Perforó: costado, 38 mm, a 120 m", "Munición derecha: destruida", "Munición izquierda: al 40 %"]);

        pierced.after = vec![0.0; armor.components.len()];
        pierced.ending = Some("¡Explotó!");
        let lines = summary(&armor, &pierced, &whole, Lang::Spanish);
        assert!(lines.len() == LINES + 1 && lines[1] == "¡Explotó!" && lines[LINES].ends_with("más"));
    }
}
