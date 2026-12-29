//! Marcas de los impactos en el metal: raspones, abolladuras, agujeros y hollín.
//!
//! En las paredes de las casas queda el revoque saltado o el hollín.
//!
//! Cada marca es un recorte de la misma malla golpeada, así se adapta a las curvas del blindaje y se mueve con la pieza. En las paredes, que son
//! planas, alcanza con un cuadrado apoyado.

use std::{collections::VecDeque, f32::consts::TAU};

use armor::Verdict;
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use map::noise;

use crate::{
    weapons::{Dice, Impact, Surface},
    world::{Restart, Scenery},
};

const MAX_MARKS: usize = 350;
/// Separación de la chapa, en metros.
const LIFT: f32 = 0.004;

pub struct MarksPlugin;

impl Plugin for MarksPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Marks>().add_systems(Startup, setup).add_systems(Update, (clean_walls, place_marks).chain());
    }
}

#[derive(Component)]
pub struct Mark;
/// Una marca en una casa: al empezar de nuevo hay que sacarla.
#[derive(Component)]
struct OnWall;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Look {
    /// Salió despedido: raspón alargado de metal brillante.
    Scrape,
    /// No pasó: cráter con pintura saltada.
    Dent,
    /// Pasó: agujero negro con el borde levantado.
    Hole,
    /// Explosión: hollín en estrella, picado por las esquirlas.
    Blast,
    /// Pared: revoque saltado, con el ladrillo a la vista.
    Chip,
}

const LOOKS: [Look; 5] = [Look::Scrape, Look::Dent, Look::Hole, Look::Blast, Look::Chip];

#[derive(Resource, Default)]
struct Marks {
    placed: VecDeque<Entity>,
    materials: Vec<Handle<StandardMaterial>>,
}

impl Marks {
    /// Anota una marca nueva y borra la más vieja si ya hay demasiadas.
    fn keep(&mut self, commands: &mut Commands, mark: Entity) {
        self.placed.push_back(mark);
        if self.placed.len() > MAX_MARKS
            && let Some(oldest) = self.placed.pop_front()
        {
            commands.entity(oldest).try_despawn();
        }
    }
}

fn setup(mut images: ResMut<Assets<Image>>, mut materials: ResMut<Assets<StandardMaterial>>, mut marks: ResMut<Marks>) {
    marks.materials = LOOKS
        .iter()
        .map(|&look| {
            let (metallic, perceptual_roughness) = match look {
                Look::Scrape => (0.15, 0.6),
                Look::Dent => (0.25, 0.6),
                Look::Hole => (0.5, 0.5),
                Look::Blast | Look::Chip => (0.0, 0.95),
            };
            materials.add(StandardMaterial {
                // Tono cálido: a la sombra, el metal claro se ve azul por el reflejo del cielo.
                base_color: if look == Look::Scrape { Color::linear_rgb(1.0, 0.80, 0.58) } else { Color::WHITE },
                base_color_texture: Some(images.add(paint(look))),
                alpha_mode: AlphaMode::Blend,
                metallic,
                perceptual_roughness,
                depth_bias: 60.0,
                ..default()
            })
        })
        .collect();
}

/// Dibuja la textura de una marca: (brillo, opacidad) para cada punto entre −1 y 1.
fn paint(look: Look) -> Image {
    let side: u32 = 256;
    let at = |i: u32| (i as f32 + 0.5) / side as f32 * 2.0 - 1.0;
    let ramp = |from: f32, to: f32, value: f32| ((value - from) / (to - from)).clamp(0.0, 1.0);
    let pixel = |x: f32, y: f32| -> ([f32; 3], f32) {
        let radius = (x * x + y * y).sqrt();
        let angle = y.atan2(x);
        let rough = noise::fbm(x * 5.0 + 3.0, y * 5.0, 4, 31);
        let edge = ramp(1.0, 0.86, radius);
        let steel = |shade: f32| [shade, shade * 0.93, shade * 0.82];
        match look {
            Look::Scrape => {
                // Entra angosto, se ensancha y termina en rayas. El tiro va hacia +y.
                let along = (y + 0.9) / 1.75;
                let width = 0.30 * (along * 3.2).clamp(0.0, 1.0) * (1.0 - along * 0.45);
                let lines = noise::fbm(x * 26.0, y * 1.6, 3, 7);
                let core = ramp(1.0, 0.55, x.abs() / width.max(0.01) + 0.5 * lines.abs() + 0.3 * rough);
                let fade = ramp(1.0, 0.45, along) * ramp(0.0, 0.06, along);
                let paint = ramp(1.0, 0.4, x.abs() / (width * 1.9).max(0.01) + 0.6 * rough);
                let shade = 0.07 + (0.40 + 0.35 * lines) * core;
                (steel(shade), (core * fade).max(0.55 * paint * fade) * edge)
            }
            Look::Dent => {
                let radius = radius + 0.16 * rough;
                let crater = ramp(0.34, 0.26, radius);
                let lip = ramp(0.10, 0.0, (radius - 0.33).abs());
                // Hoyo poco profundo: en sombra arriba e iluminado abajo. Nunca negro, para no confundirlo con un agujero.
                let hollow = crater * (0.055 + 0.16 * y);
                let shade = 0.050 + hollow + 0.10 * lip * (0.6 - y).clamp(0.0, 1.0);
                (steel(shade), ramp(0.95, 0.42, radius + 0.25 * rough).powf(1.4) * 0.95 * edge)
            }
            Look::Hole => {
                let ragged = radius + 0.035 * noise::fbm(angle.cos() * 3.0, angle.sin() * 3.0, 3, 17);
                let hole = ramp(0.27, 0.245, ragged);
                // Borde levantado como pétalos.
                let petals = 0.055 + 0.03 * (angle * 7.0).sin();
                let lip = ramp(petals, petals * 0.4, (ragged - 0.27 - petals * 0.5).abs());
                let shade = (0.035 + 0.62 * lip) * (1.0 - hole);
                let soot = ramp(1.0, 0.36, radius + 0.3 * rough).powf(1.5) * 0.9;
                (steel(shade), soot.max(lip).max(hole) * edge)
            }
            Look::Chip => {
                // Borde irregular y claro de revoque roto; adentro, ladrillo, y un hoyo oscuro en el medio.
                let ragged = radius + 0.30 * rough;
                let lost = ramp(0.62, 0.54, ragged);
                let lip = ramp(0.09, 0.0, (ragged - 0.60).abs());
                let pit = ramp(0.26, 0.10, radius + 0.10 * rough);
                let shade = (0.8 + 0.5 * rough) * (1.0 - 0.80 * pit) * (0.85 + 0.25 * y);
                let brick = [0.30, 0.135, 0.085].map(|channel: f32| channel * shade);
                let color = std::array::from_fn(|i| brick[i] + ([0.62, 0.57, 0.50][i] - brick[i]) * lip);
                (color, lost.max(lip * 0.8).max(0.35 * ramp(1.0, 0.5, ragged)) * edge)
            }
            Look::Blast => {
                let rays = noise::fbm(angle.cos() * 5.0, angle.sin() * 5.0, 4, 53);
                let reach = 0.62 + 0.75 * rays;
                let soot = ramp(reach.max(0.25), 0.10, radius).powf(0.55);
                // Picaduras de las esquirlas.
                let pit = noise::value(x * 34.0, y * 34.0, 71);
                let pits = ramp(0.86, 0.95, pit) * ramp(0.95, 0.3, radius);
                let bare = ramp(0.13, 0.07, radius + 0.05 * rough);
                let shade = 0.016 + 0.07 * bare + 0.13 * pits;
                ([shade * 1.05, shade, shade * 0.92], (soot * 0.93).max(pits * 0.8) * edge)
            }
        }
    };
    let data = (0..side * side)
        .flat_map(|i| {
            let (color, alpha) = pixel(at(i % side), at(i / side));
            let byte = |value: f32| (value.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
            [byte(color[0]), byte(color[1]), byte(color[2]), (alpha.clamp(0.0, 1.0) * 255.0) as u8]
        })
        .collect();
    let size = Extent3d { width: side, height: side, depth_or_array_layers: 1 };
    let mut image = Image::new(size, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        // Fuera del dibujo es transparente: no tiene que repetirse.
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Qué marca deja un impacto, y su medio ancho y medio largo en metros.
fn look(impact: &Impact) -> (Look, Vec2) {
    let caliber = impact.caliber;
    if impact.explosive > 0.0 && impact.report.as_ref().is_none_or(|report| report.verdict != Verdict::Penetrated) {
        // Para los 6,2 g de explosivo de una de 2 cm.
        return (Look::Blast, Vec2::splat(0.34 * (impact.explosive / 6.2).cbrt().min(3.0)));
    }
    match impact.report.as_ref().map(|report| report.verdict) {
        Some(Verdict::Penetrated) => (Look::Hole, Vec2::splat(caliber * 3.1)),
        Some(Verdict::Ricochet) => (Look::Scrape, Vec2::new(caliber * 3.4, caliber * 9.0)),
        None if impact.ricochet.is_some() => (Look::Scrape, Vec2::new(caliber * 3.4, caliber * 9.0)),
        _ => (Look::Dent, Vec2::splat(caliber * 3.4)),
    }
}

fn clean_walls(mut commands: Commands, mut restarts: MessageReader<Restart>, walls: Query<Entity, With<OnWall>>) {
    if restarts.read().count() > 0 {
        walls.iter().for_each(|mark| commands.entity(mark).despawn());
    }
}

/// Lo que queda en una pared: qué marca y su medio lado, en metros.
fn scar(impact: &Impact) -> (Look, f32) {
    if impact.explosive > 0.0 {
        (Look::Blast, 0.55 * (impact.explosive / 6.2).cbrt().min(4.0))
    } else {
        // El ladrillo salta mucho más que el acero.
        (Look::Chip, (impact.caliber * 9.0).clamp(0.06, 0.9))
    }
}

fn place_marks(
    mut commands: Commands,
    mut impacts: MessageReader<Impact>,
    mut marks: ResMut<Marks>,
    mut dice: Local<Dice>,
    mut meshes: ResMut<Assets<Mesh>>,
    parts: Query<(&GlobalTransform, &Mesh3d)>,
) {
    for impact in impacts.read() {
        if impact.surface == Surface::Masonry {
            let (look, size) = scar(impact);
            let turn = Quat::from_rotation_arc(Vec3::Z, impact.normal) * Quat::from_rotation_z(dice.range(0.0, TAU));
            let material = marks.materials[LOOKS.iter().position(|&other| other == look).unwrap_or(0)].clone();
            let place = Transform::from_translation(impact.point + impact.normal * 0.015).with_rotation(turn);
            let square = meshes.add(Rectangle::from_length(2.0 * size * dice.range(0.85, 1.2)));
            let mark =
                commands.spawn((Mark, OnWall, Scenery, Mesh3d(square), MeshMaterial3d(material), NotShadowCaster, place)).id();
            marks.keep(&mut commands, mark);
            continue;
        }
        if impact.surface != Surface::Steel {
            continue;
        }
        let Some((place, mesh)) = impact.part.and_then(|part| parts.get(part).ok()) else { continue };
        let (look, size) = look(impact);
        let slide = impact.velocity.reject_from_normalized(impact.normal).normalize_or(impact.normal.any_orthonormal_vector());
        // El raspón sigue la dirección del tiro, la abolladura tiene su luz arriba y las demás giran para no verse repetidas.
        let up = match look {
            Look::Scrape => slide,
            Look::Dent => Vec3::Y.reject_from_normalized(impact.normal).normalize_or(slide),
            _ => Quat::from_axis_angle(impact.normal, dice.range(0.0, TAU)) * slide,
        };
        // El raspón empieza donde pegó.
        let center = impact.point + if look == Look::Scrape { slide * size.y * 0.75 } else { Vec3::ZERO };
        let inverse = place.affine().inverse();
        let frame = Mat3::from_cols(
            inverse.transform_vector3(up.cross(impact.normal)).normalize(),
            inverse.transform_vector3(up).normalize(),
            inverse.transform_vector3(impact.normal).normalize(),
        );
        // Donde hay mucho relieve chico, el recorte abarca solo lo que está cerca de la superficie golpeada.
        let depth = (size.max_element() * 0.7).max(0.05);
        let size = size * dice.range(0.88, 1.15);
        let Some(patch) = meshes.get(&mesh.0).and_then(|mesh| cut(mesh, inverse.transform_point3(center), frame, size, depth))
        else {
            continue;
        };
        let material = marks.materials[LOOKS.iter().position(|&other| other == look).unwrap_or(0)].clone();
        let part = impact.part.unwrap_or(Entity::PLACEHOLDER);
        let mark =
            commands.spawn((Mark, Mesh3d(meshes.add(patch)), MeshMaterial3d(material), NotShadowCaster, ChildOf(part))).id();
        marks.keep(&mut commands, mark);
    }
}

/// Copia los triángulos de `mesh` que caen dentro de una caja y les proyecta la textura. `frame` son los ejes de la marca:
/// ancho, largo y hacia afuera.
fn cut(mesh: &Mesh, center: Vec3, frame: Mat3, size: Vec2, depth: f32) -> Option<Mesh> {
    let Some(VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { return None };
    let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { return None };
    let to_mark = frame.transpose();
    let mut out: (Vec<Vec3>, Vec<Vec3>, Vec<Vec2>) = default();
    let mut triangle = |corners: [usize; 3]| {
        let local = corners.map(|i| to_mark * (Vec3::from(positions[i]) - center) / size.extend(depth));
        let apart = |axis: usize| local.iter().all(|p| p[axis] > 1.0) || local.iter().all(|p| p[axis] < -1.0);
        if apart(0) || apart(1) || apart(2) {
            return;
        }
        let corners = corners.map(|i| (Vec3::from(positions[i]), Vec3::from(normals[i])));
        let facing = (corners[1].0 - corners[0].0).cross(corners[2].0 - corners[0].0).normalize_or_zero();
        // Lo que mira para otro lado no recibió el golpe.
        if facing.dot(frame.z_axis) < 0.3 {
            return;
        }
        for ((position, normal), local) in corners.into_iter().zip(local) {
            out.0.push(position + facing * LIFT);
            out.1.push(normal);
            out.2.push(Vec2::new(local.x, -local.y) * 0.5 + 0.5);
        }
    };
    match mesh.indices() {
        Some(Indices::U16(indices)) => {
            indices.as_chunks::<3>().0.iter().for_each(|t| triangle([t[0], t[1], t[2]].map(usize::from)))
        }
        Some(Indices::U32(indices)) => {
            indices.as_chunks::<3>().0.iter().for_each(|t| triangle([t[0], t[1], t[2]].map(|i| i as usize)))
        }
        None => (0..positions.len() / 3).for_each(|i| triangle([3 * i, 3 * i + 1, 3 * i + 2])),
    }
    let count = out.0.len() as u32;
    (count > 0).then(|| {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, out.0)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, out.1)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, out.2)
            .with_inserted_indices(Indices::U32((0..count).collect()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La marca se recorta de la superficie golpeada y no toca la de atrás.
    #[test]
    fn marks_follow_the_struck_surface() {
        let ball = Sphere::new(1.0).mesh().uv(64, 32);
        let patch = cut(&ball, Vec3::X, Mat3::from_cols(Vec3::NEG_Z, Vec3::Y, Vec3::X), Vec2::splat(0.3), 0.2).unwrap();
        let Some(VertexAttributeValues::Float32x3(points)) = patch.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
        assert!(points.len() > 20);
        assert!(points.iter().all(|&p| Vec3::from(p).x > 0.7 && (Vec3::from(p).length() - 1.0).abs() < 0.01));
        assert!(cut(&ball, Vec3::X * 3.0, Mat3::IDENTITY, Vec2::splat(0.3), 0.2).is_none());
    }
}
