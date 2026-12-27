//! Barra de integridad sobre un tanque: aparece al acertarle, va de verde a rojo y se desvanece.

use bevy::prelude::*;

use super::{Damage, TankHit};
use crate::{
    camera::{self, Orbit},
    controls::Player,
};

const SIZE: Vec2 = Vec2::new(92.0, 7.0);
/// Segundos a la vista después del último impacto, y lo que tarda en desvanecerse.
const HOLD: f32 = 2.6;
const FADE: f32 = 0.9;
/// Altura sobre el suelo del tanque, en metros.
const HEIGHT: f32 = 3.7;
/// Separación mínima con el centro del tanque, en puntos: de lejos, la barra no tiene que tapar el blanco.
const CLEARANCE: f32 = 52.0;

pub struct BarPlugin;

impl Plugin for BarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (show, update).chain().after(camera::CameraSet));
    }
}

#[derive(Component)]
struct Bar {
    tank: Entity,
    /// Segundos desde el último impacto.
    age: f32,
    /// Integridad dibujada, que baja de a poco hasta la real.
    drawn: f32,
    fill: Entity,
    ghost: Entity,
    label: Entity,
}

fn show(
    mut commands: Commands,
    mut hits: MessageReader<TankHit>,
    mut bars: Query<&mut Bar>,
    mut texts: Query<&mut Text>,
    players: Query<(), With<Player>>,
) {
    for hit in hits.read() {
        if players.contains(hit.tank) {
            continue;
        }
        if let Some(mut bar) = bars.iter_mut().find(|bar| bar.tank == hit.tank) {
            bar.age = 0.0;
            if let Ok(mut text) = texts.get_mut(bar.label) {
                text.0.clone_from(&hit.text);
            }
            continue;
        }
        let strip =
            || (Node { position_type: PositionType::Absolute, height: percent(100), ..default() }, BackgroundColor::DEFAULT);
        let ghost = commands.spawn(strip()).id();
        let fill = commands.spawn(strip()).id();
        let label = commands
            .spawn((
                Text::new(hit.text.clone()),
                TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(12.0)),
                TextLayout::justify(Justify::Center),
                Node {
                    position_type: PositionType::Absolute,
                    // Más ancho que la barra y centrado en ella.
                    width: px(300),
                    left: px(SIZE.x / 2.0 - 150.0),
                    top: px(-18),
                    ..default()
                },
            ))
            .id();
        commands
            .spawn((
                Bar { tank: hit.tank, age: 0.0, drawn: 100.0, fill, ghost, label },
                Node { position_type: PositionType::Absolute, width: px(SIZE.x), height: px(SIZE.y), ..default() },
                BackgroundColor(Color::NONE),
                Outline::new(px(1.5), px(0), Color::NONE),
                Visibility::Hidden,
            ))
            .add_children(&[ghost, fill, label]);
    }
}

fn update(
    mut commands: Commands,
    time: Res<Time>,
    camera: Single<(&Camera, &Transform), With<Orbit>>,
    tanks: Query<(&Transform, &Damage), Without<Orbit>>,
    mut bars: Query<(Entity, &mut Bar, &mut Node, &mut BackgroundColor, &mut Outline, &mut Visibility)>,
    mut parts: Query<(&mut Node, &mut BackgroundColor), Without<Bar>>,
    mut labels: Query<&mut TextColor>,
) {
    let (camera, view) = *camera;
    let lens = GlobalTransform::from(*view);
    for (entity, mut bar, mut node, mut back, mut outline, mut visibility) in &mut bars {
        bar.age += time.delta_secs();
        let alpha = 1.0 - ((bar.age - HOLD) / FADE).clamp(0.0, 1.0);
        let Some((place, damage)) = tanks.get(bar.tank).ok().filter(|_| alpha > 0.0) else {
            if tanks.contains(bar.tank) {
                *visibility = Visibility::Hidden
            } else {
                commands.entity(entity).despawn()
            }
            continue;
        };
        let on_screen = |height: f32| camera.world_to_viewport(&lens, place.translation + Vec3::Y * height).ok();
        let (Some(mut position), Some(middle)) = (on_screen(HEIGHT), on_screen(HEIGHT * 0.4)) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        position.y = position.y.min(middle.y - CLEARANCE);
        *visibility = Visibility::Inherited;
        (node.left, node.top) = (px(position.x - SIZE.x / 2.0), px(position.y - SIZE.y / 2.0));
        back.0 = Color::srgba(0.05, 0.05, 0.05, 0.65 * alpha);
        outline.color = Color::srgba(0.0, 0.0, 0.0, 0.8 * alpha);

        let level = damage.condition.integrity.clamp(0.0, 100.0) as f32;
        let gap = bar.drawn - level;
        bar.drawn = level + gap * (-time.delta_secs() * 3.5).exp();
        // Verde a pleno, amarillo por la mitad y rojo al final.
        let color = Color::hsva(level * 1.2, 0.85, 0.88, 0.95 * alpha);
        for (part, width, color) in
            [(bar.ghost, bar.drawn, Color::srgba(1.0, 0.95, 0.85, 0.85 * alpha)), (bar.fill, level, color)]
        {
            if let Ok((mut node, mut background)) = parts.get_mut(part) {
                node.width = percent(width);
                background.0 = color;
            }
        }
        if let Ok(mut text) = labels.get_mut(bar.label) {
            text.0 = Color::srgba(1.0, 1.0, 1.0, 0.95 * alpha);
        }
    }
}
