//! La pantalla del radar: medio círculo con el tanque abajo en el centro y arriba lo que hay adelante del casco.

use std::f32::consts::TAU;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
};

use super::{
    Panel, RANGE, bearing,
    radar::{BEAMS, Blip, CELLS, PERSISTENCE, Radar},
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
/// Metros entre un semicírculo y el siguiente.
const RING: f32 = 200.0;
/// Marca de un tanque.
const BRICK: Vec2 = Vec2::new(11.0, 6.0);

const PHOSPHOR: Color = Color::srgb(0.45, 0.95, 0.55);
const HOSTILE: Color = Color::srgb(1.0, 0.22, 0.14);
const FRIEND: Color = Color::srgb(0.35, 1.0, 0.40);

pub struct ScopePlugin;

impl Plugin for ScopePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(UiMaterialPlugin::<ScopeMaterial>::default())
            .add_systems(Startup, spawn)
            .add_systems(Update, (refresh, place_bricks).after(CameraSet).run_if(resource_exists::<Radar>));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct ScopeMaterial {
    #[uniform(0)]
    look: ScopeLook,
    /// Lo que se ve de cada dirección: la distancia va a lo ancho y el rumbo a lo alto.
    #[texture(1)]
    #[sampler(2)]
    echo: Handle<Image>,
}

#[derive(ShaderType, Clone, Default)]
struct ScopeLook {
    /// Dónde está el tanque y cuánto mide el radio, en partes del ancho del recuadro.
    center: Vec2,
    radius: f32,
    /// Rumbo del casco, y hacia dónde miran la antena y la torreta respecto de él, en radianes.
    heading: f32,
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
struct Brick(Entity);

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
        // Después del norte sigue el norte.
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    let look = ScopeLook {
        center: Vec2::new(0.5, (RADIUS + MARGIN) / SIZE.x),
        radius: RADIUS / SIZE.x,
        rings: RANGE / RING,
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
        for ring in 1..=(RANGE / RING) as usize {
            let distance = ring as f32 * RING;
            // Una caja angosta centrada en el semicírculo; la última, corrida para no salirse.
            let inset = if distance == RANGE { 9.0 } else { 0.0 };
            screen
                .spawn(Node {
                    position_type: PositionType::Absolute,
                    left: px(SIZE.x / 2.0 + RADIUS * distance / RANGE - 20.0 - inset),
                    bottom: px(2),
                    width: px(40),
                    justify_content: JustifyContent::Center,
                    ..default()
                })
                .with_child((Text::new(format!("{distance:.0}")), small(10.0), TextColor(PHOSPHOR.with_alpha(0.75))));
        }
    });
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
    (look.heading, look.antenna) = (radar.heading.rem_euclid(TAU), radar.offset);
    look.way = if radar.working { radar.way() } else { 0.0 };
    // En los tanques, los giros crecen hacia la izquierda.
    look.turret = player.single().map_or(0.0, |turret| -turret.yaw);
    if let Some(data) = images.get_mut(&material.echo).as_mut().and_then(|image| image.data.as_mut()) {
        data.clear();
        data.extend(radar.picture());
    }
}

/// Lugar en la pantalla de un punto del mundo, en puntos desde el tanque: derecha y arriba. Fuera del medio círculo no hay nada.
fn on_screen(way: Vec3, heading: f32) -> Option<Vec2> {
    let distance = way.xz().length();
    let (sin, cos) = (bearing(way) - heading).sin_cos();
    (distance < RANGE && cos >= 0.0).then(|| Vec2::new(sin, cos) * distance / RANGE * RADIUS)
}

fn place_bricks(
    mut commands: Commands,
    radar: Res<Radar>,
    screen: Single<Entity, With<Screen>>,
    player: Query<&Transform, With<Player>>,
    mut bricks: Query<(Entity, &Brick, &mut Node, &mut BackgroundColor)>,
) {
    let Ok(own) = player.single() else { return };
    let spot = |blip: &Blip| on_screen(blip.at - own.translation, radar.heading);
    for blip in &radar.blips {
        if !bricks.iter().any(|(_, brick, ..)| brick.0 == blip.tank) {
            let node = Node { position_type: PositionType::Absolute, width: px(BRICK.x), height: px(BRICK.y), ..default() };
            commands.spawn((Brick(blip.tank), node, BackgroundColor(Color::NONE), ChildOf(*screen)));
        }
    }
    for (entity, brick, mut node, mut color) in &mut bricks {
        let blip = radar.blips.iter().find(|blip| blip.tank == brick.0);
        let Some((blip, spot)) = blip.and_then(|blip| Some((blip, spot(blip)?))) else {
            commands.entity(entity).despawn();
            continue;
        };
        (node.left, node.top) = (px(SIZE.x / 2.0 + spot.x - BRICK.x / 2.0), px(MARGIN + RADIUS - spot.y - BRICK.y / 2.0));
        let alpha = (1.6 * (1.0 - blip.age / PERSISTENCE)).clamp(0.0, 1.0);
        color.0 = if blip.hostile { HOSTILE } else { FRIEND }.with_alpha(alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Arriba lo que está adelante del casco, a la derecha lo de la derecha, y nada de lo que quedó atrás.
    #[test]
    fn ahead_of_the_hull_is_up() {
        // El casco mira al este.
        let heading = bearing(Vec3::X);
        let near = |way: Vec3, x: f32, y: f32| on_screen(way, heading).is_some_and(|at| at.distance(Vec2::new(x, y)) < 0.1);
        assert!(near(Vec3::X * RANGE * 0.5, 0.0, RADIUS / 2.0));
        assert!(near(Vec3::new(100.0, 5.0, 100.0), RADIUS / 8.0, RADIUS / 8.0));
        assert!(on_screen(Vec3::NEG_X * 50.0, heading).is_none() && on_screen(Vec3::X * 900.0, heading).is_none());
    }
}
