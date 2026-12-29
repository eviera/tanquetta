//! Lo que hay en la calle: faroles, barriles, cajones, bancos, mesas, parvas y la fuente. El frente mira hacia +Z y el pie está en el
//! origen.

use bevy::prelude::*;
use map::town::{FOUNTAIN, Thing};

use super::shape::{Paint, Shape, Stuff, paint};

const WOOD: Paint = paint(Stuff::Planks, [1.05, 0.98, 0.90]);
const OLD_WOOD: Paint = paint(Stuff::Planks, [0.80, 0.74, 0.68]);
const HOOP: Paint = paint(Stuff::Plain, [0.20, 0.18, 0.17]);
const CAST: Paint = paint(Stuff::Plain, [0.09, 0.12, 0.11]);
const STONE: Paint = paint(Stuff::Ashlar, [0.88, 0.86, 0.82]);

/// Altura de la luz de un farol.
pub const LANTERN: f32 = 4.05;

/// Cuántos modelos distintos hay de cada cosa.
pub const VARIANTS: u32 = 3;

pub fn build(thing: Thing, variant: u32) -> Option<Shape> {
    let mut shape = Shape::default();
    match thing {
        // Los hace el mismo sistema que los del campo.
        Thing::Tree => return None,
        Thing::Lamp => lamp(&mut shape),
        Thing::Barrel => barrel(&mut shape, variant),
        Thing::Crate => crates(&mut shape, variant),
        Thing::Bench => bench(&mut shape),
        Thing::Table => table(&mut shape),
        Thing::Fountain => fountain(&mut shape),
        Thing::Hay => hay(&mut shape, variant),
    }
    Some(shape)
}

fn lamp(shape: &mut Shape) {
    let base = [
        (0.20, -0.4),
        (0.20, 0.12),
        (0.13, 0.2),
        (0.13, 0.75),
        (0.08, 0.85),
        (0.05, 1.0),
        (0.04, 3.5),
        (0.08, 3.56),
        (0.05, 3.65),
    ];
    shape.lathe(Vec3::ZERO, &base, 8, CAST);
    shape.beam(Vec3::new(-0.32, 3.3, 0.0), Vec3::new(0.32, 3.3, 0.0), Vec3::Y, Vec2::splat(0.018), CAST);
    // Los cuatro vidrios se abren hacia arriba.
    let glass = Paint { stuff: Stuff::Glass, tint: [1.0; 3], extra: 1.0 };
    let (a, b, low, high) = (0.10, 0.19, 3.68, 4.2);
    for i in 0..4 {
        let turn = Quat::from_rotation_y(i as f32 * std::f32::consts::FRAC_PI_2);
        let p = |x: f32, y: f32, z: f32| turn * Vec3::new(x, y, z);
        let points = [p(-a, low, a), p(a, low, a), p(b, high, b), p(-b, high, b)];
        shape.face_with(&points, &[[0.4, 0.6], [0.6, 0.6], [0.6, 0.4], [0.4, 0.4]], turn * Vec3::Z, glass);
        shape.beam(p(a, low, a), p(b, high, b), Vec3::X, Vec2::splat(0.014), CAST);
    }
    shape.lathe(Vec3::ZERO, &[(0.15, 3.64), (0.15, 3.68), (0.0, 3.68)], 4, CAST);
    shape.lathe(Vec3::ZERO, &[(0.32, 4.2), (0.10, 4.42), (0.05, 4.48), (0.06, 4.56), (0.0, 4.64)], 8, CAST);
}

fn one_barrel(shape: &mut Shape) {
    shape.lathe(
        Vec3::ZERO,
        &[(0.27, 0.0), (0.33, 0.24), (0.345, 0.45), (0.33, 0.66), (0.27, 0.9), (0.24, 0.9), (0.24, 0.86), (0.0, 0.86)],
        14,
        WOOD,
    );
    for (y, r) in [(0.05, 0.288), (0.22, 0.333), (0.66, 0.338), (0.83, 0.295)] {
        shape.lathe(Vec3::ZERO, &[(r, y), (r + 0.008, y), (r + 0.008, y + 0.05), (r - 0.005, y + 0.05)], 14, HOOP);
    }
}

fn barrel(shape: &mut Shape, variant: u32) {
    one_barrel(shape);
    if variant > 0 {
        shape.at(Transform::from_xyz(0.70, 0.0, 0.12).with_rotation(Quat::from_rotation_y(1.1)));
        one_barrel(shape);
    }
    if variant > 1 {
        // Uno acostado adelante.
        let turn = Quat::from_rotation_y(0.4) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        shape.at(Transform::from_xyz(0.75, 0.34, 0.95).with_rotation(turn));
        one_barrel(shape);
    }
}

fn one_crate(shape: &mut Shape, half: Vec3) {
    let (h, bar) = (half, 0.045);
    shape.block(Vec3::new(-h.x, 0.0, -h.z), Vec3::new(h.x, 2.0 * h.y, h.z), OLD_WOOD);
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let at = Vec3::new(x * h.x, 0.0, z * h.z);
        shape.block(at - Vec3::new(bar, 0.0, bar), at + Vec3::new(bar, 2.0 * h.y + 0.02, bar), WOOD);
    }
    for y in [0.0, 2.0 * h.y - 0.09] {
        let out = 0.022;
        shape.block(Vec3::new(-h.x - out, y, -h.z - out), Vec3::new(h.x + out, y + 0.09, h.z + out), WOOD);
    }
}

fn crates(shape: &mut Shape, variant: u32) {
    one_crate(shape, Vec3::new(0.42, 0.30, 0.32));
    if variant > 0 {
        shape.at(Transform::from_xyz(0.06, 0.62, 0.02).with_rotation(Quat::from_rotation_y(0.35)));
        one_crate(shape, Vec3::new(0.34, 0.22, 0.27));
    }
    if variant > 1 {
        shape.at(Transform::from_xyz(-0.95, 0.0, 0.08).with_rotation(Quat::from_rotation_y(-0.2)));
        one_crate(shape, Vec3::new(0.38, 0.36, 0.34));
    }
}

fn bench(shape: &mut Shape) {
    let green = paint(Stuff::Painted, [0.32, 0.44, 0.36]);
    for z in [-0.16, -0.02, 0.12] {
        shape.block(Vec3::new(-0.85, 0.42, z), Vec3::new(0.85, 0.46, z + 0.11), green);
    }
    for y in [0.60, 0.76] {
        shape.block(Vec3::new(-0.85, y, -0.27), Vec3::new(0.85, y + 0.11, -0.23), green);
    }
    for x in [-0.7, 0.7] {
        shape.block(Vec3::new(x - 0.03, 0.0, -0.22), Vec3::new(x + 0.03, 0.42, -0.16), CAST);
        shape.block(Vec3::new(x - 0.03, 0.0, 0.16), Vec3::new(x + 0.03, 0.42, 0.22), CAST);
        shape.block(Vec3::new(x - 0.03, 0.36, -0.22), Vec3::new(x + 0.03, 0.42, 0.22), CAST);
        shape.beam(Vec3::new(x, 0.38, -0.18), Vec3::new(x, 0.9, -0.29), Vec3::X, Vec2::splat(0.025), CAST);
    }
}

fn table(shape: &mut Shape) {
    let top = paint(Stuff::Smooth, [0.80, 0.78, 0.73]);
    shape.lathe(Vec3::ZERO, &[(0.24, 0.0), (0.05, 0.06), (0.03, 0.12), (0.03, 0.70)], 8, CAST);
    shape.lathe(Vec3::ZERO, &[(0.36, 0.70), (0.38, 0.72), (0.38, 0.74), (0.0, 0.74)], 16, top);
    for turn in [1.2f32, -1.5] {
        shape.at(Transform::from_rotation(Quat::from_rotation_y(turn)) * Transform::from_xyz(0.0, 0.0, 0.62));
        let cane = paint(Stuff::Painted, [0.66, 0.52, 0.34]);
        shape.block(Vec3::new(-0.20, 0.42, -0.20), Vec3::new(0.20, 0.46, 0.20), cane);
        for (x, z) in [(-0.17, -0.17), (0.17, -0.17), (0.17, 0.17), (-0.17, 0.17)] {
            shape.block(Vec3::new(x - 0.015, 0.0, z - 0.015), Vec3::new(x + 0.015, 0.43, z + 0.015), cane);
        }
        shape.block(Vec3::new(-0.19, 0.45, 0.17), Vec3::new(-0.15, 0.88, 0.20), cane);
        shape.block(Vec3::new(0.15, 0.45, 0.17), Vec3::new(0.19, 0.88, 0.20), cane);
        shape.block(Vec3::new(-0.19, 0.66, 0.17), Vec3::new(0.19, 0.88, 0.195), cane);
    }
    shape.at(Transform::IDENTITY);
}

fn fountain(shape: &mut Shape) {
    let r = FOUNTAIN;
    let water = Paint { stuff: Stuff::Glass, tint: [0.35, 0.45, 0.42], extra: 0.0 };
    shape.lathe(
        Vec3::ZERO,
        &[
            (r + 0.25, -0.8),
            (r + 0.25, 0.14),
            (r, 0.14),
            (r, 0.72),
            (r + 0.08, 0.72),
            (r + 0.08, 0.86),
            (r - 0.32, 0.86),
            (r - 0.32, 0.5),
        ],
        12,
        STONE,
    );
    shape.lathe(Vec3::ZERO, &[(r - 0.3, 0.62), (0.0, 0.62)], 12, water);
    shape.lathe(
        Vec3::ZERO,
        &[
            (0.52, 0.4),
            (0.52, 1.0),
            (0.30, 1.15),
            (0.24, 2.0),
            (0.36, 2.15),
            (0.95, 2.36),
            (1.0, 2.5),
            (0.88, 2.5),
            (0.2, 2.36),
            (0.16, 3.1),
            (0.26, 3.2),
            (0.14, 3.45),
            (0.20, 3.65),
            (0.0, 3.95),
        ],
        12,
        STONE,
    );
}

/// Parva alrededor de un palo, como las de antes de la guerra.
fn hay(shape: &mut Shape, variant: u32) {
    let straw = paint(Stuff::OldPlaster, [[0.98, 0.80, 0.46], [0.90, 0.72, 0.42], [0.86, 0.74, 0.50]][variant as usize % 3]);
    shape.lathe(
        Vec3::ZERO,
        &[(1.35, -0.2), (1.62, 0.5), (1.70, 1.2), (1.45, 1.9), (0.95, 2.6), (0.35, 3.2), (0.0, 3.35)],
        14,
        straw,
    );
    shape.lathe(Vec3::ZERO, &[(0.05, 3.0), (0.04, 3.9), (0.0, 3.9)], 5, WOOD);
}
