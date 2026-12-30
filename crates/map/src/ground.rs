use glam::{FloatExt, Vec3};

use crate::{Land, Layout, Shape};

/// Lado del terreno jugable, en metros.
pub const SIZE: f32 = 2000.0;
/// Separación entre muestras del mapa de alturas.
pub const STEP: f32 = 1.25;
pub const SAMPLES: usize = (SIZE / STEP) as usize + 1;

/// Alturas precalculadas de un terreno. Es la única fuente de verdad sobre el suelo.
pub struct Ground {
    shape: Shape,
    heights: Vec<f32>,
    town: Option<Layout>,
}

impl Ground {
    pub fn new(land: &Land) -> Self {
        let shape = Shape::new(land.clone());
        let mut heights = vec![0.0; SAMPLES * SAMPLES];
        let workers = std::thread::available_parallelism().map_or(4, |count| count.get());
        // Franjas finas y repartidas: las montañas cuestan más que la llanura.
        let mut shares: Vec<Vec<(usize, &mut [f32])>> = (0..workers).map(|_| Vec::new()).collect();
        for (row, line) in heights.chunks_mut(SAMPLES).enumerate() {
            shares[row % workers].push((row, line));
        }
        std::thread::scope(|scope| {
            for share in shares {
                scope.spawn(|| {
                    for (row, line) in share {
                        for (col, height) in line.iter_mut().enumerate() {
                            *height = shape.at(col as f32 * STEP - SIZE / 2.0, row as f32 * STEP - SIZE / 2.0);
                        }
                    }
                });
            }
        });
        let town = shape.land().town.map(|town| Layout::on(town, shape.roads()));
        Self { shape, heights, town }
    }

    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// El pueblo, si el mapa tiene uno.
    pub fn town(&self) -> Option<&Layout> {
        self.town.as_ref()
    }

    pub fn sample(&self, col: usize, row: usize) -> f32 {
        self.heights[row.min(SAMPLES - 1) * SAMPLES + col.min(SAMPLES - 1)]
    }

    /// Altura del suelo en metros, interpolada entre muestras. Vale adentro del mapa; afuera, repite la del borde.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let to_grid = |v: f32| ((v + SIZE / 2.0) / STEP).clamp(0.0, (SAMPLES - 1) as f32 - 0.001);
        let (gx, gz) = (to_grid(x), to_grid(z));
        let (col, row) = (gx as usize, gz as usize);
        let (u, v) = (gx.fract(), gz.fract());
        let near = self.sample(col, row).lerp(self.sample(col + 1, row), u);
        let far = self.sample(col, row + 1).lerp(self.sample(col + 1, row + 1), u);
        near.lerp(far, v)
    }

    /// Altura de la malla que se ve de cerca, que une las muestras con triángulos. Es para lo que va pegado al suelo.
    pub fn surface(&self, x: f32, z: f32) -> f32 {
        let to_grid = |v: f32| ((v + SIZE / 2.0) / STEP).clamp(0.0, (SAMPLES - 1) as f32 - 0.001);
        let (gx, gz) = (to_grid(x), to_grid(z));
        let (col, row, u, v) = (gx as usize, gz as usize, gx.fract(), gz.fract());
        let (right, far) = (self.sample(col + 1, row), self.sample(col, row + 1));
        // La diagonal va de la esquina derecha a la lejana.
        let (corner, u, v) =
            if u + v < 1.0 { (self.sample(col, row), u, v) } else { (self.sample(col + 1, row + 1), 1.0 - v, 1.0 - u) };
        corner + u * (right - corner) + v * (far - corner)
    }

    /// Perpendicular al suelo, promediada sobre `reach` metros para cada lado.
    pub fn normal(&self, x: f32, z: f32, reach: f32) -> Vec3 {
        Vec3::new(
            self.height(x - reach, z) - self.height(x + reach, z),
            2.0 * reach,
            self.height(x, z - reach) - self.height(x, z + reach),
        )
        .normalize()
    }

    /// Pendiente en grados.
    pub fn slope(&self, x: f32, z: f32, reach: f32) -> f32 {
        self.normal(x, z, reach).y.clamp(0.0, 1.0).acos().to_degrees()
    }
}
