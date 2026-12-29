//! La pantalla del radar: medio círculo con el tanque abajo en el centro y arriba lo que hay adelante del casco.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
};

use super::{
    Panel, Reach,
    radar::{BEAMS, Blip, CELLS, Radar},
};
use crate::{
    camera::CameraSet,
    controls::{Player, Switch},
    vehicle::Turret,
};

/// Radio del medio círculo, el margen que lo rodea y el renglón de abajo, en puntos.
const RADIUS: f32 = 146.0;
const MARGIN: f32 = 6.0;
const FOOT: f32 = 17.0;
const SIZE: Vec2 = Vec2::new(2.0 * (RADIUS + MARGIN), RADIUS + MARGIN + FOOT);
/// Semicírculos de distancia.
const RINGS: usize = 4;
/// Marca de un tanque.
const BRICK: Vec2 = Vec2::new(11.0, 6.0);

const PHOSPHOR: Color = Color::srgb(0.45, 0.95, 0.55);
const CONTACT: Color = Color::srgb(0.62, 1.0, 0.66);

pub struct ScopePlugin;

impl Plugin for ScopePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(UiMaterialPlugin::<ScopeMaterial>::default())
            .add_systems(Startup, spawn)
            .add_systems(Update, (number, refresh, place_bricks).after(CameraSet).run_if(resource_exists::<Radar>));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct ScopeMaterial {
    #[uniform(0)]
    look: ScopeLook,
    /// Lo que se ve de cada dirección: la distancia va a lo ancho y la dirección, a lo alto.
    #[texture(1)]
    #[sampler(2)]
    echo: Handle<Image>,
}

#[derive(ShaderType, Clone, Default)]
struct ScopeLook {
    /// Dónde está el tanque y cuánto mide el radio, en partes del ancho del recuadro.
    center: Vec2,
    radius: f32,
    /// Hacia dónde miran la antena y la torreta respecto del casco, en radianes.
    antenna: f32,
    turret: f32,
    /// Hacia qué lado gira la antena; 0 si no anda.
    way: f32,
    rings: f32,
}

impl UiMaterial for ScopeMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/radar.wesl".into()
    }
}

#[derive(Component)]
struct Screen;
/// Marca de un tanque, en la pantalla.
#[derive(Component)]
struct Brick(u32);
/// La distancia escrita al pie de un semicírculo.
#[derive(Component)]
struct Ring(usize);

fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut materials: ResMut<Assets<ScopeMaterial>>) {
    let size = Extent3d { width: CELLS as u32, height: BEAMS as u32, depth_or_array_layers: 1 };
    let mut echo = Image::new_fill(
        size,
        TextureDimension::D2,
        &[0],
        TextureFormat::R8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    echo.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    let look = ScopeLook {
        center: Vec2::new(0.5, (RADIUS + MARGIN) / SIZE.x),
        radius: RADIUS / SIZE.x,
        rings: RINGS as f32,
        ..default()
    };
    let material = materials.add(ScopeMaterial { look, echo: images.add(echo) });
    let screen = Node {
        position_type: PositionType::Absolute,
        right: px(12),
        bottom: px(12),
        width: px(SIZE.x),
        height: px(SIZE.y),
        ..default()
    };
    commands.spawn((Panel(Switch::Radar), Screen, screen, MaterialNode(material))).with_children(|screen| {
        for ring in 1..=RINGS {
            // Una caja angosta centrada en el semicírculo; la última, corrida para no salirse.
            let inset = if ring == RINGS { 9.0 } else { 0.0 };
            screen
                .spawn(Node {
                    position_type: PositionType::Absolute,
                    left: px(SIZE.x / 2.0 + RADIUS * ring as f32 / RINGS as f32 - 20.0 - inset),
                    bottom: px(2),
                    width: px(40),
                    justify_content: JustifyContent::Center,
                    ..default()
                })
                .with_child((Ring(ring), Text::default(), small(10.0), TextColor(PHOSPHOR.with_alpha(0.75))));
        }
    });
}

fn number(reach: Res<Reach>, mut rings: Query<(&Ring, &mut Text)>) {
    if reach.is_changed() {
        for (ring, mut text) in &mut rings {
            text.0 = format!("{:.0}", reach.0 * ring.0 as f32 / RINGS as f32);
        }
    }
}

fn small(size: f32) -> TextFont {
    TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(size))
}

/// Pasa a la pantalla lo que recibió la antena.
fn refresh(
    radar: Res<Radar>,
    screen: Single<(&MaterialNode<ScopeMaterial>, &Visibility), With<Screen>>,
    player: Query<&Turret, With<Player>>,
    mut materials: ResMut<Assets<ScopeMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let (node, visibility) = *screen;
    if *visibility == Visibility::Hidden {
        return;
    }
    let Some(mut material) = materials.get_mut(&node.0) else { return };
    let look = &mut material.look;
    look.antenna = radar.offset;
    look.way = if radar.working { radar.way() } else { 0.0 };
    // En los tanques, los giros crecen hacia la izquierda.
    look.turret = player.single().map_or(0.0, |turret| -turret.yaw);
    if let Some(data) = images.get_mut(&material.echo).as_mut().and_then(|image| image.data.as_mut()) {
        data.clear();
        data.extend(radar.picture());
    }
}

fn place_bricks(
    mut commands: Commands,
    radar: Res<Radar>,
    screen: Single<Entity, With<Screen>>,
    mut bricks: Query<(Entity, &Brick, &mut BackgroundColor)>,
) {
    for blip in &radar.blips {
        if !bricks.iter().any(|(_, brick, _)| brick.0 == blip.id) {
            commands.spawn((Brick(blip.id), place(blip), BackgroundColor(Color::NONE), ChildOf(*screen)));
        }
    }
    for (entity, brick, mut color) in &mut bricks {
        match radar.blips.iter().find(|blip| blip.id == brick.0) {
            Some(blip) => {
                color.0 = CONTACT.with_alpha(blip.glow());
                commands.entity(entity).insert(place(blip));
            }
            None => commands.entity(entity).despawn(),
        }
    }
}

/// Lugar de una marca en el recuadro.
fn place(blip: &Blip) -> Node {
    let center = Vec2::new(SIZE.x / 2.0, MARGIN + RADIUS) + Vec2::new(blip.spot.x, -blip.spot.y) * RADIUS;
    Node {
        position_type: PositionType::Absolute,
        left: px(center.x - BRICK.x / 2.0),
        top: px(center.y - BRICK.y / 2.0),
        width: px(BRICK.x),
        height: px(BRICK.y),
        ..default()
    }
}
