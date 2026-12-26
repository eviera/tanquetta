//! Ruido determinista para generar el terreno y repartir objetos.

/// Valor pseudoaleatorio en [0, 1) para una celda entera.
pub fn hash(x: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add((z as u32).wrapping_mul(0x85EB_CA77))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Ruido de valor suave en [0, 1).
pub fn value(x: f32, z: f32, seed: u32) -> f32 {
    let (ix, iz) = (x.floor(), z.floor());
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (fade(x - ix), fade(z - iz));
    let at = |dx, dz| hash(ix as i32 + dx, iz as i32 + dz, seed);
    let near = at(0, 0) + (at(1, 0) - at(0, 0)) * u;
    let far = at(0, 1) + (at(1, 1) - at(0, 1)) * u;
    near + (far - near) * v
}

/// Suma de octavas, centrada en 0 y dentro de [−1, 1].
pub fn fbm(x: f32, z: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut scale) = (0.0, 1.0, 0.0, 1.0);
    for i in 0..octaves {
        sum += amplitude * (value(x * scale, z * scale, seed + i) * 2.0 - 1.0);
        total += amplitude;
        amplitude *= 0.5;
        scale *= 2.03;
    }
    sum / total
}

/// Crestas afiladas en [0, 1], para montañas.
pub fn ridged(x: f32, z: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut scale, mut weight) = (0.0, 1.0, 0.0, 1.0, 1.0);
    for i in 0..octaves {
        let ridge = 1.0 - (value(x * scale, z * scale, seed + i) * 2.0 - 1.0).abs();
        let ridge = ridge * ridge * weight;
        weight = (ridge * 1.8).clamp(0.0, 1.0);
        sum += ridge * amplitude;
        total += amplitude;
        amplitude *= 0.5;
        scale *= 2.07;
    }
    sum / total
}
