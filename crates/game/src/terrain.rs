//! Forma del terreno provisorio: una suma de ondas suaves. El definitivo llega en la fase 7.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Lado del terreno, en metros.
pub const SIZE: f32 = 2000.0;
/// Cuadrados por lado de la malla.
const CELLS: u32 = 400;

/// Altura del suelo en metros para una posición del plano XZ.
pub fn height(x: f32, z: f32) -> f32 {
    let dunes = 2.2 * (x * 0.011 + (z * 0.006).sin() * 1.4).sin() * (z * 0.009).cos();
    let ripples = 0.35 * (x * 0.047 + z * 0.021).sin() * (z * 0.039 - x * 0.013).sin();
    // Elevación hacia el norte (−Z), para que el horizonte no quede chato.
    let djebel = 70.0 * smoothstep(550.0, 950.0, -z + 90.0 * (x * 0.004).sin());
    dunes + ripples + djebel * (0.75 + 0.25 * (x * 0.013).sin())
}

/// Normal del suelo, por diferencias centrales.
pub fn normal(x: f32, z: f32) -> Vec3 {
    const D: f32 = 0.5;
    Vec3::new(
        height(x - D, z) - height(x + D, z),
        2.0 * D,
        height(x, z - D) - height(x, z + D),
    )
    .normalize()
}

/// Transform apoyado sobre el suelo, inclinado según la pendiente y mirando hacia `yaw`.
pub fn resting_transform(x: f32, z: f32, yaw: f32) -> Transform {
    let tilt = Quat::from_rotation_arc(Vec3::Y, normal(x, z));
    Transform::from_xyz(x, height(x, z), z).with_rotation(tilt * Quat::from_rotation_y(yaw))
}

pub fn build_mesh() -> Mesh {
    let side = CELLS + 1;
    let step = SIZE / CELLS as f32;
    let count = (side * side) as usize;
    let (mut positions, mut normals, mut uvs) = (
        Vec::with_capacity(count),
        Vec::with_capacity(count),
        Vec::with_capacity(count),
    );
    for row in 0..side {
        for col in 0..side {
            let x = col as f32 * step - SIZE / 2.0;
            let z = row as f32 * step - SIZE / 2.0;
            positions.push([x, height(x, z), z]);
            normals.push(normal(x, z).to_array());
            uvs.push([x / 4.0, z / 4.0]);
        }
    }
    let mut indices = Vec::with_capacity((CELLS * CELLS * 6) as usize);
    for row in 0..CELLS {
        for col in 0..CELLS {
            let a = row * side + col;
            let (b, c, d) = (a + 1, a + side, a + side + 1);
            indices.extend([a, c, b, b, c, d]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normals_point_up() {
        for i in -20..=20 {
            for j in -20..=20 {
                assert!(normal(i as f32 * 45.0, j as f32 * 45.0).y > 0.7);
            }
        }
    }

    #[test]
    fn resting_tank_matches_ground() {
        let transform = resting_transform(120.0, -80.0, 0.7);
        assert_eq!(transform.translation.y, height(120.0, -80.0));
        assert!(transform.up().dot(normal(120.0, -80.0)) > 0.9999);
    }
}
