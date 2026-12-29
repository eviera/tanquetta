//! El dibujo del mapa visto desde arriba: relieve sombreado con curvas de nivel. Lo usan el editor y el minimapa del juego.

use std::f32::consts::FRAC_1_SQRT_2;

use crate::{Ground, SIZE, noise, smoothstep};

/// Qué se muestra de fondo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Colores según la altura, con curvas de nivel.
    Relief,
    /// Colores parecidos a los del juego.
    Satellite,
    /// Por dónde puede andar un tanque.
    Slopes,
}

/// Separación entre curvas de nivel según la escala, en metros.
pub fn contour_step(scale: f32) -> f32 {
    match scale {
        s if s < 0.9 => 10.0,
        s if s < 3.0 => 5.0,
        s if s < 8.0 => 2.0,
        _ => 1.0,
    }
}

type Rgb = [f32; 3];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn ramp(stops: &[(f32, Rgb)], t: f32) -> Rgb {
    let next = stops.iter().position(|stop| stop.0 >= t).unwrap_or(stops.len() - 1).max(1);
    let ((from, a), (to, b)) = (stops[next - 1], stops[next]);
    mix(a, b, ((t - from) / (to - from)).clamp(0.0, 1.0))
}

/// Pinta una parte del mundo en una imagen de `size` píxeles, en RGBA. `corner` es la esquina noroeste, `metres` lo que mide cada
/// píxel y `step` la separación entre curvas de nivel. Fuera del mapa queda transparente.
pub fn paint(ground: &Ground, style: Style, corner: (f32, f32), metres: f32, size: [usize; 2], step: f32) -> Vec<[u8; 4]> {
    let [width, height] = size;
    let mut pixels = vec![[0; 4]; width * height];
    let workers = std::thread::available_parallelism().map_or(4, |count| count.get());
    let share = height.div_ceil(workers * 4).max(1);
    let next = std::sync::Mutex::new(pixels.chunks_mut(share * width).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((band, lines)) = next.lock().ok().and_then(|mut bands| bands.next()) {
                    for (i, pixel) in lines.iter_mut().enumerate() {
                        let (col, row) = (i % width, band * share + i / width);
                        let x = corner.0 + (col as f32 + 0.5) * metres;
                        let z = corner.1 + (row as f32 + 0.5) * metres;
                        *pixel = shade(ground, style, x, z, metres, step);
                    }
                }
            });
        }
    });
    pixels
}

fn shade(ground: &Ground, style: Style, x: f32, z: f32, metres: f32, step: f32) -> [u8; 4] {
    let height = ground.height(x, z);
    let normal = ground.normal(x, z, metres.clamp(1.25, 6.0));
    let climb = (normal.x * normal.x + normal.z * normal.z).sqrt() / normal.y;
    // La luz viene del noroeste, como en los mapas impresos. En la llanura se exagera para que se noten las ondulaciones.
    let boost = 2.6 - 1.4 * smoothstep(0.05, 0.6, climb);
    let (nx, nz) = (normal.x * boost, normal.z * boost);
    let light = (-0.5 * nx + FRAC_1_SQRT_2 * normal.y - 0.5 * nz) / (nx * nx + normal.y * normal.y + nz * nz).sqrt();
    let light = 0.38 + 0.88 * light.max(0.0);

    let color = match style {
        Style::Relief => ramp(
            &[
                (-14.0, [0.62, 0.70, 0.55]),
                (-3.0, [0.76, 0.78, 0.60]),
                (4.0, [0.89, 0.84, 0.65]),
                (18.0, [0.88, 0.74, 0.50]),
                (55.0, [0.77, 0.57, 0.37]),
                (120.0, [0.63, 0.45, 0.33]),
                (230.0, [0.86, 0.82, 0.78]),
            ],
            height,
        ),
        Style::Satellite => {
            let patch = 0.5 + 0.5 * noise::fbm(x / 63.0, z / 63.0, 3, 77);
            let sand = mix([0.80, 0.64, 0.43], [0.70, 0.55, 0.37], patch);
            mix(sand, [0.52, 0.40, 0.29], smoothstep(0.22, 0.65, climb))
        }
        // Los límites son los del conductor que patrulla (14°) y los del Panzer II en arena (unos 30°).
        Style::Slopes => {
            let slope = climb.atan().to_degrees();
            let gentle = mix([0.55, 0.72, 0.48], [0.93, 0.80, 0.40], smoothstep(11.0, 16.0, slope));
            mix(gentle, [0.80, 0.28, 0.22], smoothstep(24.0, 30.0, slope))
        }
    };
    let mut color = color.map(|channel| channel * light);
    if style != Style::Satellite && climb > 0.004 {
        // Distancia a la curva de nivel más cercana, en píxeles.
        let turns = height / step;
        let line = turns.round();
        let away = (turns - line).abs() * step / climb / metres;
        let main = line.rem_euclid(5.0) == 0.0;
        // Donde las curvas se amontonan, quedan solo las principales.
        let crowded = smoothstep(4.0, 9.0, step / climb / metres);
        let (thick, dark) = if main { (1.1, 0.62) } else { (0.6, 0.38 * crowded) };
        let ink = dark * (thick + 0.5 - away).clamp(0.0, 1.0);
        color = mix(color, [0.36, 0.22, 0.12], ink);
    }
    let edge = SIZE / 2.0 - x.abs().max(z.abs());
    if edge < 0.0 {
        return [0; 4];
    }
    let [r, g, b] = color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0) as u8);
    [r, g, b, 255]
}
