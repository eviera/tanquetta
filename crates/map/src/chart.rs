//! El dibujo del mapa visto desde arriba: relieve sombreado con curvas de nivel. Lo usan el editor y el minimapa del juego.

use std::f32::consts::FRAC_1_SQRT_2;

use glam::Vec2;

use crate::{
    Climate, Ground, SIZE, noise, parcel, smoothstep,
    town::{Building, Cover, Layout, Look, Purpose},
};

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

/// Color de lo que cultiva cada lote, visto desde lejos.
fn crop(lot: f32) -> Rgb {
    [[0.42, 0.50, 0.26], [0.50, 0.55, 0.29], [0.68, 0.60, 0.33], [0.46, 0.36, 0.25]][kind(lot)]
}

/// Qué hay en un lote, según su número: 0 pasto, 1 pasto alto, 2 trigo y 3 tierra recién arada.
pub fn kind(lot: f32) -> usize {
    [0.46, 0.66, 0.84].iter().filter(|&&limit| lot >= limit).count()
}

fn roof(house: &Building) -> Rgb {
    let tone = 0.9 + 0.2 * noise::hash(house.seed as i32, 3, 9);
    let color = match house.cover {
        Cover::Tile => [0.68, 0.36, 0.25],
        Cover::MossyTile => [0.52, 0.40, 0.30],
        Cover::Slate => [0.40, 0.43, 0.49],
        Cover::Iron => [0.55, 0.50, 0.47],
    };
    // La iglesia y la municipalidad se distinguen: sirven para ubicarse.
    let color =
        if matches!(house.purpose, Purpose::Church | Purpose::TownHall) { mix(color, [0.80, 0.70, 0.45], 0.55) } else { color };
    color.map(|channel| channel * tone)
}

const ASPHALT: Rgb = [0.52, 0.52, 0.53];

/// Lo que se ve de un pueblo en un punto, y cuánto tapa lo que hay debajo.
fn town_color(town: &Layout, at: Vec2) -> Option<(Rgb, f32)> {
    Some(match town.look(at)? {
        // El agua que cae hacia el noroeste recibe la luz.
        Look::Roof(house, fall) => {
            let light = 0.86 - 0.26 * fall.dot(Vec2::splat(FRAC_1_SQRT_2));
            (roof(house).map(|channel| channel * light), 1.0)
        }
        Look::Fence => ([0.36, 0.33, 0.29], 1.0),
        Look::Paved => (ASPHALT, 1.0),
        Look::Square => ([0.76, 0.71, 0.62], 1.0),
        Look::Mud => ([0.62, 0.51, 0.39], 1.0),
        Look::Green(mud) => (mix([0.50, 0.62, 0.33], [0.56, 0.46, 0.33], mud), 1.0),
        Look::Yard(worn) => ([0.66, 0.60, 0.44], 0.55 * worn),
    })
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

    let green = ground.shape().land().climate == Climate::Countryside;
    let color = match style {
        Style::Relief if green => ramp(
            &[
                (-14.0, [0.55, 0.68, 0.50]),
                (0.0, [0.70, 0.78, 0.56]),
                (18.0, [0.84, 0.83, 0.60]),
                (55.0, [0.80, 0.68, 0.45]),
                (120.0, [0.66, 0.50, 0.36]),
                (230.0, [0.86, 0.82, 0.78]),
            ],
            height,
        ),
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
        Style::Satellite if green => {
            let lot = parcel(Vec2::new(x, z), ground.shape().land().seed);
            let color = mix(crop(lot.crop), [0.44, 0.47, 0.27], 0.25 + 0.3 * noise::value(x / 23.0, z / 23.0, 78));
            // Entre las casas no se siembra.
            let built = ground.town().is_some_and(|town| town.inside(Vec2::new(x, z), 14.0));
            let color = if built { [0.45, 0.53, 0.27] } else { color };
            let color = if !built && lot.hedge && lot.edge < 2.2 { [0.20, 0.27, 0.13] } else { color };
            mix(color, [0.40, 0.38, 0.33], smoothstep(0.32, 0.75, climb))
        }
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
    if SIZE / 2.0 - x.abs().max(z.abs()) < 0.0 {
        return [0; 4];
    }
    if let Some(town) = ground.town().filter(|town| town.covers(Vec2::new(x, z))) {
        // Cuatro muestras por píxel: las casas son chicas y con una sola quedan dentadas.
        const QUARTERS: [(f32, f32); 4] = [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)];
        let under = color;
        let looks = QUARTERS.map(|(i, j)| town_color(town, Vec2::new(x + i * metres, z + j * metres)));
        color = [0.0; 3];
        for look in looks {
            let seen = look.map_or(under, |(over, weight)| mix(under, over, weight));
            color = std::array::from_fn(|i| color[i] + 0.25 * seen[i]);
        }
    } else if let Some(edge) = ground.shape().roads().distance(Vec2::new(x, z)) {
        color = mix(color, ASPHALT, (0.5 - edge / metres).clamp(0.0, 1.0));
    }
    let [r, g, b] = color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0) as u8);
    [r, g, b, 255]
}
