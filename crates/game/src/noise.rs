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

/// Ruido de gradiente en [−1, 1]. A diferencia del de valor, no marca la grilla en las cumbres.
pub fn gradient(x: f32, z: f32, seed: u32) -> f32 {
    let (ix, iz) = (x.floor(), z.floor());
    let (fx, fz) = (x - ix, z - iz);
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let corner = |dx: i32, dz: i32| {
        let (sin, cos) = (hash(ix as i32 + dx, iz as i32 + dz, seed) * std::f32::consts::TAU).sin_cos();
        cos * (fx - dx as f32) + sin * (fz - dz as f32)
    };
    let (u, v) = (fade(fx), fade(fz));
    let near = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * u;
    let far = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * u;
    ((near + (far - near) * v) * 1.5).clamp(-1.0, 1.0)
}

/// Suma de octavas, centrada en 0 y dentro de [−1, 1].
pub fn fbm(x: f32, z: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut scale) = (0.0, 1.0, 0.0, 1.0);
    for i in 0..octaves {
        // Cada octava va rotada, para que el relieve no se alinee con los ejes.
        let (sin, cos) = (0.6 + i as f32 * 1.13).sin_cos();
        sum += amplitude * gradient((x * cos - z * sin) * scale, (x * sin + z * cos) * scale, seed + i);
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
        // Cada octava va rotada, para que las crestas no se alineen.
        let (sin, cos) = (i as f32 * 1.13).sin_cos();
        let (rx, rz) = ((x * cos - z * sin) * scale, (x * sin + z * cos) * scale);
        let ridge = 1.0 - gradient(rx, rz, seed + i).abs() * 1.35;
        let ridge = ridge.max(0.0).powi(2) * weight;
        weight = (ridge * 1.7).clamp(0.0, 1.0);
        sum += ridge * amplitude;
        total += amplitude;
        amplitude *= 0.5;
        scale *= 2.07;
    }
    sum / total
}
