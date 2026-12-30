//! El minimapa: un pedazo del mapa del editor, con el norte arriba y el tanque propio siempre en el centro.
//!
//! La imagen es la que el editor guardó al lado del mapa; si falta o es de otro terreno, se dibuja al empezar. Muestra a todos los
//! enemigos salvo a los que están entre las casas: a esos hay que encontrarlos, con los ojos o con el radar.

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    math::Rot2,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use map::{SIZE as WORLD, minimap::PIXELS};

use super::{Panel, RANGE, Reach, bearing, radar::Radar};
use crate::{
    ai::{Lines, eyes, landmarks},
    camera::CameraSet,
    controls::{Player, Switch},
    damage::Dying,
    tank::TankModel,
    terrain::Terrain,
    vehicle::{Tank, Turret},
    world::LayOut,
};

/// Lado del recuadro, en puntos.
const SIDE: f32 = 204.0;
/// Alto al que empieza y al que termina, desde abajo.
const FOOT: f32 = 90.0;
pub const TOP: f32 = FOOT + SIDE + 2.0;
/// Largo de la escala, en partes de lo que abarca.
const RULE: f32 = 0.25;
/// Segundos entre una mirada y la siguiente, y cuánto queda marcado un enemigo que se volvió a esconder. ESTIMADO.
const GLANCE: f32 = 0.2;
const MEMORY: f32 = 8.0;

/// Los colores del editor.
const OWN: Color = Color::srgb(0.20, 0.47, 0.84);
const ENEMY: Color = Color::srgb(0.81, 0.20, 0.17);
const WRECK: Color = Color::srgb(0.27, 0.26, 0.24);
const INK: Color = Color::srgb(0.06, 0.08, 0.10);

pub struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Sheet>()
            .init_resource::<Zoom>()
            .init_resource::<Found>()
            .add_systems(LayOut, draw)
            .add_systems(Startup, spawn)
            .add_systems(
                Update,
                (unfold.run_if(resource_changed::<Sheet>), (zoom, search, follow, place_tanks).chain().after(CameraSet)),
            );
    }
}

/// La imagen del mapa que se juega.
#[derive(Resource, Default)]
struct Sheet(Handle<Image>);

/// Metros que abarca ahora mismo: al entrar a un pueblo se acerca de a poco.
#[derive(Resource)]
struct Zoom(f32);

impl Default for Zoom {
    fn default() -> Self {
        Self(RANGE)
    }
}

impl Zoom {
    /// Puntos por metro.
    fn scale(&self) -> f32 {
        SIDE / (2.0 * self.0)
    }
}

/// Segundos que le quedan en el minimapa a cada enemigo que se encontró entre las casas.
#[derive(Resource, Default)]
struct Found(HashMap<Entity, f32>);

fn draw(terrain: Res<Terrain>, mut images: ResMut<Assets<Image>>, mut sheet: ResMut<Sheet>, mut found: ResMut<Found>) {
    found.0.clear();
    let pixels = map::minimap::find(terrain.shape().land()).unwrap_or_else(|| {
        info!("el mapa no tiene un minimapa guardado que le corresponda: se dibuja ahora");
        map::minimap::draw(&terrain)
    });
    let size = Extent3d { width: PIXELS as u32, height: PIXELS as u32, depth_or_array_layers: 1 };
    let mut image = Image::new_uninit(size, TextureDimension::D2, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    image.texture_descriptor.mip_level_count = PIXELS.ilog2() + 1;
    image.data = Some(shrink(pixels, PIXELS));
    image.sampler = ImageSampler::linear();
    sheet.0 = images.add(image);
}

/// La imagen seguida de sus versiones cada vez más chicas: sin ellas, de lejos las casas y las curvas de nivel titilan.
fn shrink(pixels: Vec<[u8; 4]>, side: usize) -> Vec<u8> {
    let (mut level, mut side) = (pixels, side);
    let mut data = level.as_flattened().to_vec();
    while side > 1 {
        let half = side / 2;
        let pixel = |i: usize| {
            let corner = i / half * 2 * side + i % half * 2;
            let four = [corner, corner + 1, corner + side, corner + side + 1].map(|at| level[at]);
            std::array::from_fn(|channel| (four.iter().map(|pixel| pixel[channel] as u16).sum::<u16>() / 4) as u8)
        };
        level = (0..half * half).map(pixel).collect();
        side = half;
        data.extend_from_slice(level.as_flattened());
    }
    data
}

fn zoom(time: Res<Time>, reach: Res<Reach>, mut zoom: ResMut<Zoom>) {
    if zoom.0 != reach.0 {
        zoom.0 += (reach.0 - zoom.0) * (1.0 - (-7.0 * time.delta_secs()).exp());
        if (zoom.0 / reach.0 - 1.0).abs() < 0.005 {
            zoom.0 = reach.0;
        }
    }
}

/// Busca a los enemigos que están entre las casas. Los de afuera se ven siempre.
#[expect(clippy::too_many_arguments, clippy::type_complexity, reason = "sistema de Bevy")]
fn search(
    time: Res<Time>,
    terrain: Option<Res<Terrain>>,
    radar: Option<Res<Radar>>,
    reach: Res<Reach>,
    lines: Lines,
    mut wait: Local<f32>,
    mut found: ResMut<Found>,
    player: Query<(Entity, &Tank, &Transform), With<Player>>,
    others: Query<(Entity, &Tank, &Transform), (Without<Player>, Without<Dying>)>,
) {
    found.0.retain(|_, left| {
        *left -= time.delta_secs();
        *left > 0.0
    });
    *wait -= time.delta_secs();
    let (Some(terrain), true, Ok((own, Tank(spec), place))) = (terrain, *wait <= 0.0, player.single()) else { return };
    *wait = GLANCE;
    let Some(town) = terrain.town() else { return };
    let eyes = eyes(spec, *place);
    for (tank, Tank(spec), at) in &others {
        if !town.covers(at.translation.xz()) {
            continue;
        }
        let near = at.translation.distance(eyes) < reach.0.max(RANGE);
        let seen = || landmarks(spec).iter().any(|&point| lines.free(eyes, at.transform_point(point), [own, tank]));
        if radar.as_ref().is_some_and(|radar| radar.shows(tank)) || near && seen() {
            found.0.insert(tank, MEMORY);
        }
    }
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
/// La escala: su línea y su número.
#[derive(Component)]
struct Rule;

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
                bottom: px(FOOT),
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
                absolute.clone(),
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
                rule.spawn((Rule, text(String::new(), 10.0)));
                rule.spawn((
                    Node { width: px(RULE * SIDE / 2.0), height: px(2), ..default() },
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
fn follow(
    zoom: Res<Zoom>,
    player: Query<&Transform, With<Player>>,
    mut land: Single<&mut Node, With<Land>>,
    mut rule: Single<&mut Text, With<Rule>>,
) {
    if zoom.is_changed() {
        rule.0 = format!("{:.0} m", RULE * zoom.0);
        (land.width, land.height) = (px(WORLD * zoom.scale()), px(WORLD * zoom.scale()));
    }
    let Ok(own) = player.single() else { return };
    let corner = Vec2::splat(SIDE / 2.0) - (own.translation.xz() + WORLD / 2.0) * zoom.scale();
    (land.left, land.top) = (px(corner.x), px(corner.y));
}

type Seen<'a> = (Entity, &'a Transform, &'a TankModel, Option<&'a Turret>, Has<Dying>, Has<Player>);

#[expect(clippy::too_many_arguments, clippy::type_complexity, reason = "sistema de Bevy")]
fn place_tanks(
    mut commands: Commands,
    frame: Single<Entity, With<Frame>>,
    zoom: Res<Zoom>,
    terrain: Option<Res<Terrain>>,
    found: Res<Found>,
    tanks: Query<Seen>,
    mut figures: Query<
        (Entity, &Figure, &mut Node, &mut UiTransform, &mut BackgroundColor, &mut Visibility, &Children),
        Without<Barrel>,
    >,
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
    let town = terrain.as_ref().and_then(|terrain| terrain.town());
    for (entity, figure, mut node, mut turned, mut color, mut visibility, children) in &mut figures {
        let Ok((_, at, model, turret, dying, own)) = tanks.get(figure.0) else {
            commands.entity(entity).despawn();
            continue;
        };
        let spot = Vec2::splat(SIDE / 2.0) + (at.translation - center).xz() * zoom.scale();
        let (Val::Px(width), Val::Px(height)) = (node.width, node.height) else { continue };
        (node.left, node.top) = (px(spot.x - width / 2.0), px(spot.y - height / 2.0));
        turned.rotation = Rot2::radians(bearing(*at.forward()));
        let hidden = !own
            && !(dying || model.wreck)
            && !found.0.contains_key(&figure.0)
            && town.is_some_and(|town| town.covers(at.translation.xz()));
        visibility.set_if_neq(if hidden { Visibility::Hidden } else { Visibility::Inherited });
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
