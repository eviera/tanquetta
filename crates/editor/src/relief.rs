//! El fondo del mapa, y el generador de terrenos que trabaja aparte para no trabar la ventana. El dibujo está en `map::chart`.

use std::sync::{
    Arc,
    mpsc::{Receiver, Sender, channel},
};

use eframe::egui::{Color32, ColorImage, Context, Rect, Vec2};
use map::{Ground, KINDS, Land, Sprout, chart, sow};

pub use map::chart::{Style, contour_step};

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

/// Pinta la parte del mundo que ocupa `world` en una imagen de `size` píxeles. `scale` es la de la pantalla, en puntos por metro.
pub fn paint(field: &Field, style: Style, world: Rect, size: [usize; 2], scale: f32) -> ColorImage {
    let metres = world.width() / size[0] as f32;
    let pixels = chart::paint(&field.ground, style, (world.min.x, world.min.y), metres, size, contour_step(scale));
    ColorImage::new(size, pixels.into_iter().map(|[r, g, b, a]| Color32::from_rgba_premultiplied(r, g, b, a)).collect())
}

/// Altura y pendiente en grados de un punto.
pub fn probe(field: &Field, at: Vec2) -> (f32, f32) {
    (field.ground.height(at.x, at.y), field.ground.slope(at.x, at.y, 2.5))
}
