//! El fondo del mapa: relieve sombreado con curvas de nivel, y el generador que trabaja aparte para no trabar la ventana.

use std::sync::{
    Arc,
    mpsc::{Receiver, Sender, channel},
};

use eframe::egui::{Color32, ColorImage, Context, Rect, Vec2};
use map::{Ground, KINDS, Land, SIZE, Sprout, smoothstep, sow};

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

/// Un terreno terminado, con lo que crece en él.
pub struct Field {
    pub land: Land,
    pub ground: Ground,
    /// Rocas y plantas. Las piedras sueltas no figuran: son decenas de miles y no estorban.
    pub sprouts: Vec<Sprout>,
}

impl Field {
    pub fn new(land: Land) -> Self {
        let ground = Ground::new(&land);
        let sprouts = (0..KINDS.len()).filter(|&kind| KINDS[kind].name != "stone").flat_map(|kind| sow(&ground, kind, &[]));
        let sprouts = sprouts.collect();
        Self { land, ground, sprouts }
    }
}

/// Genera terrenos en otro hilo. Si se le piden varios seguidos, hace solo el último.
pub struct Workshop {
    orders: Sender<Land>,
    ready: Receiver<Field>,
    /// El último pedido que todavía no llegó.
    pending: Option<Land>,
}

impl Workshop {
    pub fn new(ctx: Context) -> Self {
        let (orders, inbox) = channel::<Land>();
        let (outbox, ready) = channel();
        std::thread::spawn(move || {
            while let Ok(mut land) = inbox.recv() {
                while let Ok(newer) = inbox.try_recv() {
                    land = newer;
                }
                if outbox.send(Field::new(land)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { orders, ready, pending: None }
    }

    /// Pide este terreno, si no es el que ya está o el que está en camino.
    pub fn request(&mut self, land: &Land, current: &Land) {
        let wanted = self.pending.as_ref().unwrap_or(current);
        if wanted != land {
            self.pending = Some(land.clone());
            _ = self.orders.send(land.clone());
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// El terreno recién terminado, si hay uno.
    pub fn collect(&mut self) -> Option<Arc<Field>> {
        self.ready.try_iter().last().map(|field| self.receive(field))
    }

    /// Espera a que termine.
    #[cfg(test)]
    pub fn wait(&mut self) -> Option<Arc<Field>> {
        let mut last = None;
        while self.busy() {
            let field = self.ready.recv().ok()?;
            last = Some(self.receive(field));
        }
        last
    }

    fn receive(&mut self, field: Field) -> Arc<Field> {
        if self.pending.as_ref() == Some(&field.land) {
            self.pending = None;
        }
        Arc::new(field)
    }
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

/// Pinta la parte del mundo que ocupa `world` en una imagen de `size` píxeles. `scale` es la de la pantalla, en puntos por metro.
pub fn paint(field: &Field, style: Style, world: Rect, size: [usize; 2], scale: f32) -> ColorImage {
    let [width, height] = size;
    let mut pixels = vec![Color32::TRANSPARENT; width * height];
    let metres = world.width() / width as f32;
    let step = contour_step(scale);
    let workers = std::thread::available_parallelism().map_or(4, |count| count.get());
    let share = height.div_ceil(workers * 4).max(1);
    let next = std::sync::Mutex::new(pixels.chunks_mut(share * width).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((band, lines)) = next.lock().ok().and_then(|mut bands| bands.next()) {
                    for (i, pixel) in lines.iter_mut().enumerate() {
                        let (col, row) = (i % width, band * share + i / width);
                        let x = world.min.x + (col as f32 + 0.5) * metres;
                        let z = world.min.y + (row as f32 + 0.5) * metres;
                        *pixel = shade(field, style, x, z, metres, step);
                    }
                }
            });
        }
    });
    ColorImage::new(size, pixels)
}

fn shade(field: &Field, style: Style, x: f32, z: f32, metres: f32, step: f32) -> Color32 {
    let ground = &field.ground;
    let height = ground.height(x, z);
    let normal = ground.normal(x, z, metres.clamp(1.25, 6.0));
    let climb = (normal.x * normal.x + normal.z * normal.z).sqrt() / normal.y;
    // La luz viene del noroeste, como en los mapas impresos. En la llanura se exagera para que se noten las ondulaciones.
    let boost = 2.6 - 1.4 * smoothstep(0.05, 0.6, climb);
    let (nx, nz) = (normal.x * boost, normal.z * boost);
    let light =
        (-0.5 * nx + std::f32::consts::FRAC_1_SQRT_2 * normal.y - 0.5 * nz) / (nx * nx + normal.y * normal.y + nz * nz).sqrt();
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
            let patch = 0.5 + 0.5 * map::noise::fbm(x / 63.0, z / 63.0, 3, 77);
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
        return Color32::TRANSPARENT;
    }
    let [r, g, b] = color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0) as u8);
    Color32::from_rgb(r, g, b)
}

/// Altura y pendiente en grados de un punto.
pub fn probe(field: &Field, at: Vec2) -> (f32, f32) {
    (field.ground.height(at.x, at.y), field.ground.slope(at.x, at.y, 2.5))
}
