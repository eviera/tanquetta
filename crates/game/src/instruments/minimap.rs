//! El minimapa: un pedazo del mapa del editor, con el norte arriba y el tanque propio siempre en el centro.

use bevy::{
    asset::RenderAssetUsages,
    math::Rot2,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use map::{SIZE as WORLD, chart};

use super::{Panel, RANGE, bearing};
use crate::{
    camera::CameraSet,
    controls::{Player, Switch},
    damage::Dying,
    tank::TankModel,
    terrain::Terrain,
    vehicle::Turret,
    world::LayOut,
};

/// Lado del recuadro, en puntos.
const SIDE: f32 = 204.0;
/// Puntos por metro.
const SCALE: f32 = SIDE / (2.0 * RANGE);
/// Lado de la imagen del mapa entero, en píxeles.
const PIXELS: usize = 1024;
/// Metros entre curvas de nivel.
const CONTOURS: f32 = 10.0;
/// Largo de la escala, en metros.
const RULE: f32 = 200.0;

/// Los colores del editor.
const OWN: Color = Color::srgb(0.20, 0.47, 0.84);
const ENEMY: Color = Color::srgb(0.81, 0.20, 0.17);
const WRECK: Color = Color::srgb(0.27, 0.26, 0.24);
const INK: Color = Color::srgb(0.06, 0.08, 0.10);

pub struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Sheet>()
            .add_systems(LayOut, draw)
            .add_systems(Startup, spawn)
            .add_systems(Update, (unfold.run_if(resource_changed::<Sheet>), (follow, place_tanks).chain().after(CameraSet)));
    }
}

/// La imagen del mapa que se juega.
#[derive(Resource, Default)]
struct Sheet(Handle<Image>);

fn draw(terrain: Res<Terrain>, mut images: ResMut<Assets<Image>>, mut sheet: ResMut<Sheet>) {
    let metres = WORLD / PIXELS as f32;
    let corner = (-WORLD / 2.0, -WORLD / 2.0);
    let pixels = chart::paint(&terrain, chart::Style::Relief, corner, metres, [PIXELS; 2], CONTOURS);
    let size = Extent3d { width: PIXELS as u32, height: PIXELS as u32, depth_or_array_layers: 1 };
    let format = TextureFormat::Rgba8UnormSrgb;
    let data = pixels.into_flattened();
    sheet.0 = images.add(Image::new(size, TextureDimension::D2, data, format, RenderAssetUsages::RENDER_WORLD));
}

#[derive(Component)]
struct Frame;
#[derive(Component)]
struct Land;
/// La figura de un tanque, y la torreta que lleva encima.
#[derive(Component)]
struct Figure(Entity);
#[derive(Component)]
struct Barrel;

fn spawn(mut commands: Commands) {
    let ink = Color::srgba(1.0, 1.0, 1.0, 0.92);
    let shadow = TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK };
    let text = |text: String, size: f32| {
        (Text::new(text), TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(size)), TextColor(ink), shadow)
    };
    let absolute = Node { position_type: PositionType::Absolute, ..default() };
    commands
        .spawn((
            Panel(Switch::Map),
            Node {
                left: px(12),
                bottom: px(90),
                width: px(SIDE + 2.0),
                height: px(SIDE + 2.0),
                border: UiRect::all(px(1)),
                ..absolute.clone()
            },
            BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.35)),
        ))
        .with_children(|panel| {
            let window = Node { width: px(SIDE), height: px(SIDE), overflow: Overflow::clip(), ..absolute.clone() };
            // Más allá del borde del mapa no hay nada dibujado.
            panel.spawn((Frame, window, BackgroundColor(Color::srgba(0.09, 0.13, 0.16, 0.85)))).with_child((
                Land,
                ImageNode::default(),
                Node { width: px(WORLD * SCALE), height: px(WORLD * SCALE), ..absolute.clone() },
            ));
            let top = Node { width: percent(100), top: px(1), justify_content: JustifyContent::Center, ..absolute.clone() };
            panel.spawn((top, ZIndex(1))).with_child(text("N".into(), 12.0));
            let rule = Node {
                left: px(6),
                bottom: px(5),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(1),
                ..absolute.clone()
            };
            panel.spawn((rule, ZIndex(1))).with_children(|rule| {
                rule.spawn(text(format!("{RULE:.0} m"), 10.0));
                rule.spawn((
                    Node { width: px(RULE * SCALE), height: px(2), ..default() },
                    BackgroundColor(ink),
                    Outline::new(px(0.5), px(0), Color::srgba(0.0, 0.0, 0.0, 0.6)),
                ));
            });
        });
}

fn unfold(sheet: Res<Sheet>, mut land: Single<&mut ImageNode, With<Land>>) {
    land.image = sheet.0.clone();
}

/// Corre el mapa para que el tanque quede en el centro.
fn follow(player: Query<&Transform, With<Player>>, mut land: Single<&mut Node, With<Land>>) {
    let Ok(own) = player.single() else { return };
    let corner = Vec2::splat(SIDE / 2.0) - (own.translation.xz() + WORLD / 2.0) * SCALE;
    (land.left, land.top) = (px(corner.x), px(corner.y));
}

type Seen<'a> = (Entity, &'a Transform, &'a TankModel, Option<&'a Turret>, Has<Dying>, Has<Player>);

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn place_tanks(
    mut commands: Commands,
    frame: Single<Entity, With<Frame>>,
    tanks: Query<Seen>,
    mut figures: Query<(Entity, &Figure, &mut Node, &mut UiTransform, &mut BackgroundColor, &Children), Without<Barrel>>,
    mut barrels: Query<&mut UiTransform, With<Barrel>>,
) {
    let Some(center) = tanks.iter().find(|tank| tank.5).map(|tank| tank.1.translation) else { return };
    for (tank, _, model, .., own) in &tanks {
        if figures.iter().any(|(_, figure, ..)| figure.0 == tank) {
            continue;
        }
        // Más grande que a escala: un Sherman mediría menos de un punto.
        let (long, wide) = model.model.sheet().size;
        let size = Vec2::new(8.0, 8.0 * (long / wide).min(1.9));
        let node = Node {
            position_type: PositionType::Absolute,
            width: px(size.x),
            height: px(size.y),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(2)),
            ..default()
        };
        // Va del centro hacia adelante, y gira alrededor del centro del tanque.
        let barrel = Node {
            position_type: PositionType::Absolute,
            left: px(size.x / 2.0 - 2.0),
            top: px(size.y / 2.0 - 11.0),
            width: px(2),
            height: px(20),
            ..default()
        };
        let tip = Node { width: px(2), height: px(10), ..default() };
        // El propio, por encima de los demás.
        commands
            .spawn((Figure(tank), node, BorderColor::all(INK), BackgroundColor::DEFAULT, ZIndex(own as i32), ChildOf(*frame)))
            .with_children(|figure| {
                figure.spawn((Barrel, barrel, UiTransform::default())).with_child((tip, BackgroundColor(Color::WHITE)));
            });
    }
    for (entity, figure, mut node, mut turned, mut color, children) in &mut figures {
        let Ok((_, at, model, turret, dying, own)) = tanks.get(figure.0) else {
            commands.entity(entity).despawn();
            continue;
        };
        let spot = Vec2::splat(SIDE / 2.0) + (at.translation - center).xz() * SCALE;
        let (Val::Px(width), Val::Px(height)) = (node.width, node.height) else { continue };
        (node.left, node.top) = (px(spot.x - width / 2.0), px(spot.y - height / 2.0));
        turned.rotation = Rot2::radians(bearing(*at.forward()));
        color.0 = match own {
            _ if dying || model.wreck => WRECK,
            true => OWN,
            false => ENEMY,
        };
        for child in children {
            if let Ok(mut barrel) = barrels.get_mut(*child) {
                barrel.rotation = Rot2::radians(-turret.map_or(0.0, |turret| turret.yaw));
            }
        }
    }
}
