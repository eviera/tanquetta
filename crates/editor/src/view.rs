//! Qué parte del mapa se ve y a qué escala.

use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use map::SIZE;

/// Ancho de las reglas del borde, en puntos.
pub const RULER: f32 = 18.0;
/// Puntos de pantalla por metro, de lo más lejos a lo más cerca.
const SCALES: (f32, f32) = (0.15, 24.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Punto del mundo en el centro de la pantalla: (este, sur).
    pub center: Vec2,
    pub scale: f32,
    /// Lugar de la ventana donde se dibuja el mapa.
    pub rect: Rect,
    /// Muestra el mapa entero, y lo sigue mostrando aunque la ventana cambie de tamaño.
    pub whole: bool,
}

impl View {
    pub fn new() -> Self {
        Self { center: Vec2::ZERO, scale: 0.0, rect: Rect::ZERO, whole: true }
    }

    pub fn to_screen(self, world: Vec2) -> Pos2 {
        self.rect.center() + (world - self.center) * self.scale
    }

    pub fn to_world(self, screen: Pos2) -> Vec2 {
        self.center + (screen - self.rect.center()) / self.scale
    }

    /// Muestra el mapa entero.
    pub fn fit(&mut self) {
        // Las reglas ocupan el borde de arriba y el de la izquierda.
        self.scale = (self.rect.size().min_elem() - RULER - 16.0).max(100.0) / SIZE;
        self.center = Vec2::splat(-RULER / 2.0) / self.scale;
        self.whole = true;
    }

    pub fn look_at(&mut self, world: Vec2) {
        self.center = world;
        self.scale = self.scale.max(1.6);
        self.hold();
    }

    pub fn pan(&mut self, points: Vec2) {
        self.center -= points / self.scale;
        self.hold();
    }

    /// Acerca o aleja sin que se mueva el punto que está bajo el puntero.
    pub fn zoom(&mut self, factor: f32, around: Pos2) {
        let fixed = self.to_world(around);
        self.scale = (self.scale * factor).clamp(SCALES.0, SCALES.1);
        self.center = fixed - (around - self.rect.center()) / self.scale;
        self.hold();
    }

    /// El mapa no se puede perder de vista.
    fn hold(&mut self) {
        self.whole = false;
        let half = Vec2::splat(SIZE / 2.0);
        self.center = self.center.clamp(-half, half);
    }

    /// Lo que se ve del mapa, en metros.
    pub fn world_rect(self) -> Rect {
        let corner = |p: Pos2| self.to_world(p).to_pos2();
        let map = Rect::from_center_size(pos2(0.0, 0.0), vec2(SIZE, SIZE));
        Rect::from_min_max(corner(self.rect.min), corner(self.rect.max)).intersect(map)
    }

    /// Lugar del mapa entero en la pantalla.
    pub fn map_rect(self) -> Rect {
        let half = Vec2::splat(SIZE / 2.0);
        Rect::from_min_max(self.to_screen(-half), self.to_screen(half))
    }
}

/// Lado de los cuadros de la cuadrícula, en metros. Las columnas van de la A a la T, de oeste a este, y las filas del 1 al 20,
/// de norte a sur.
pub const SQUARE: f32 = 100.0;

/// Nombre del cuadro donde cae un punto: «K11».
pub fn square(at: Vec2) -> String {
    let index = |v: f32| (((v + SIZE / 2.0) / SQUARE) as i32).clamp(0, (SIZE / SQUARE) as i32 - 1);
    format!("{}{}", column(index(at.x)), index(at.y) + 1)
}

pub fn column(index: i32) -> char {
    (b'A' + index as u8) as char
}

/// Coordenadas en metros desde la esquina suroeste, como en un mapa militar: hacia el este y hacia el norte.
pub fn coordinates(at: Vec2) -> (f32, f32) {
    (at.x + SIZE / 2.0, SIZE / 2.0 - at.y)
}

/// Rumbo de un punto a otro, en grados desde el norte hacia el este.
pub fn bearing(from: Vec2, to: Vec2) -> f32 {
    let way = to - from;
    way.x.atan2(-way.y).to_degrees().rem_euclid(360.0)
}

/// Dirección de un rumbo.
pub fn direction(heading: f32) -> Vec2 {
    let (sin, cos) = heading.to_radians().sin_cos();
    vec2(sin, -cos)
}
