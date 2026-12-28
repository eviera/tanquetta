//! Ruido en tres dimensiones para las nubes, que se repite sin costuras.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{ComputeTaskPool, TaskPool},
};
use map::noise::hash;

/// Lado, en puntos.
pub const SIDE: usize = 64;

fn at(cell: IVec3, period: i32, seed: u32) -> f32 {
    let cell = cell.rem_euclid(IVec3::splat(period));
    hash(cell.x, cell.z, seed + cell.y as u32 * 131)
}

/// Ondulaciones suaves.
fn smooth(p: Vec3, period: i32, seed: u32) -> f32 {
    let p = p * period as f32;
    let (i, f) = (p.floor().as_ivec3(), p.fract_gl());
    let u = f * f * (3.0 - 2.0 * f);
    let edge = |y: i32, z: i32| at(i + IVec3::new(0, y, z), period, seed).lerp(at(i + IVec3::new(1, y, z), period, seed), u.x);
    edge(0, 0).lerp(edge(1, 0), u.y).lerp(edge(0, 1).lerp(edge(1, 1), u.y), u.z)
}

/// Bultos redondos: 1 en el centro de cada uno y 0 lejos.
fn lumps(p: Vec3, period: i32, seed: u32) -> f32 {
    let p = p * period as f32;
    let (i, f) = (p.floor().as_ivec3(), p.fract_gl());
    let mut nearest = 1.0_f32;
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let cell = IVec3::new(x, y, z);
                let spot = Vec3::new(at(i + cell, period, seed), at(i + cell, period, seed + 7), at(i + cell, period, seed + 13));
                nearest = nearest.min((cell.as_vec3() + spot - f).length_squared());
            }
        }
    }
    1.0 - nearest.sqrt().min(1.0)
}

/// Reparte los valores parejo entre 0 y 1: así una cobertura del 30 % tapa cerca del 30 %.
fn level(values: &mut [f32]) {
    let mut order: Vec<u32> = (0..values.len() as u32).collect();
    order.sort_unstable_by(|a, b| values[*a as usize].total_cmp(&values[*b as usize]));
    let last = (values.len() - 1) as f32;
    for (rank, &i) in order.iter().enumerate() {
        values[i as usize] = rank as f32 / last;
    }
}

/// Forma de las nubes en el rojo, y detalle para deshilachar los bordes en el verde.
fn values() -> (Vec<f32>, Vec<f32>) {
    let slab = |z: usize| {
        (0..SIDE * SIDE)
            .map(|i| {
                let p = (Vec3::new((i % SIDE) as f32, (i / SIDE) as f32, z as f32) + 0.5) / SIDE as f32;
                let waves = 0.55 * smooth(p, 3, 1) + 0.30 * smooth(p, 6, 2) + 0.15 * smooth(p, 12, 3);
                let puffs = 0.60 * lumps(p, 4, 40) + 0.28 * lumps(p, 8, 80) + 0.12 * lumps(p, 16, 120);
                let detail = 0.62 * lumps(p, 8, 200) + 0.38 * lumps(p, 16, 240);
                (waves + 0.75 * puffs, detail)
            })
            .collect::<Vec<_>>()
    };
    let slabs = ComputeTaskPool::get_or_init(TaskPool::default).scope(|scope| {
        let slab = &slab;
        (0..SIDE).for_each(|z| scope.spawn(async move { slab(z) }));
    });
    let (mut shape, mut detail): (Vec<f32>, Vec<f32>) = slabs.into_iter().flatten().unzip();
    level(&mut shape);
    level(&mut detail);
    (shape, detail)
}

pub fn texture() -> Image {
    let (shape, detail) = values();
    let data = shape.iter().zip(&detail).flat_map(|(a, b)| [(a * 255.0) as u8, (b * 255.0) as u8]).collect();
    let side = SIDE as u32;
    let size = Extent3d { width: side, height: side, depth_or_array_layers: side };
    let mut image = Image::new(size, TextureDimension::D3, data, TextureFormat::Rg8Unorm, RenderAssetUsages::RENDER_WORLD);
    let repeat = ImageAddressMode::Repeat;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: repeat,
        address_mode_v: repeat,
        address_mode_w: repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_repeats_without_seams_and_is_spread_evenly() {
        let (shape, _) = values();
        let point = |x: usize, y: usize, z: usize| shape[z * SIDE * SIDE + y * SIDE + x];
        let jump = |a: usize, b: usize| {
            let steps = (0..SIDE * SIDE).map(|i| (point(a, i % SIDE, i / SIDE) - point(b, i % SIDE, i / SIDE)).abs());
            steps.sum::<f32>() / (SIDE * SIDE) as f32
        };
        assert!(jump(SIDE - 1, 0) < 1.5 * jump(30, 31), "{} contra {}", jump(SIDE - 1, 0), jump(30, 31));
        let over = shape.iter().filter(|value| **value > 0.7).count() as f32 / shape.len() as f32;
        assert!((over - 0.3).abs() < 0.01, "{over}");
    }
}
