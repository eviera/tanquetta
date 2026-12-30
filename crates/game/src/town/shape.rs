//! Con qué se arman las casas: caras planas, cajas, cilindros y paredes con huecos, cada una con su material y su color.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Materiales, en el orden de las capas de `house_color.ktx2` (`tools/textures/build_town.py`). Los tres últimos los dibuja
/// `building.wesl` sin esas texturas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuff {
    Plaster,
    OldPlaster,
    Rubble,
    Ashlar,
    Brick,
    Tile,
    MossyTile,
    Slate,
    Planks,
    Painted,
    Iron,
    Smooth,
    /// Vidrio: de noche algunos tienen luz.
    Glass,
    /// Color liso: hierro, tela, paja.
    Plain,
    /// Cartel de un negocio.
    Sign,
}

impl Stuff {
    /// Metros que abarca cada textura.
    fn span(self) -> f32 {
        match self {
            Self::Plaster | Self::OldPlaster => 2.6,
            Self::Rubble => 2.1,
            Self::Ashlar => 2.4,
            Self::Brick => 1.15,
            Self::Tile | Self::MossyTile => 2.2,
            Self::Slate => 3.0,
            Self::Planks => 1.9,
            Self::Painted => 1.3,
            Self::Iron => 2.4,
            Self::Smooth => 3.2,
            Self::Glass | Self::Plain | Self::Sign => 1.0,
        }
    }
}

/// Material y color de una cara.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub stuff: Stuff,
    /// Multiplica a la textura, en sRGB.
    pub tint: [f32; 3],
    /// En el vidrio, cuánta luz tiene de noche. En un cartel, cuál es.
    pub extra: f32,
}

pub const fn paint(stuff: Stuff, tint: [f32; 3]) -> Paint {
    Paint { stuff, tint, extra: 0.0 }
}

pub const fn bare(stuff: Stuff) -> Paint {
    paint(stuff, [1.0; 3])
}

/// Una malla que se va armando. `place` ubica lo que se agrega.
#[derive(Default)]
pub struct Shape {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    marks: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    pub place: Transform,
    /// Para mirar de lejos: las paredes van sin huecos, con las ventanas pintadas encima, y se saltea lo que no llega a verse.
    pub coarse: bool,
}

/// Lo más chico que se nota en una casa lejana, y lo que sobresale tan poco que alcanza con su cara de adelante, en metros.
const SMALL: f32 = 0.11;
const FLAT: f32 = 0.16;

impl Shape {
    pub fn new(coarse: bool) -> Self {
        Self { coarse, ..default() }
    }

    pub fn at(&mut self, place: Transform) -> &mut Self {
        self.place = place;
        self
    }

    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    /// Un polígono convexo y plano, visto de frente en sentido antihorario. La textura se mide en metros desde el origen de la cara.
    pub fn face(&mut self, points: &[Vec3], look: Paint) {
        let normal = (points[1] - points[0]).cross(points[2] - points[0]).normalize_or(Vec3::Y);
        // La textura queda derecha: hacia arriba de la pared o del techo.
        let across = Vec3::Y.cross(normal).try_normalize().unwrap_or(Vec3::X);
        let up = normal.cross(across);
        let span = look.stuff.span();
        let uvs: Vec<_> = points.iter().map(|p| [p.dot(across) / span, -p.dot(up) / span]).collect();
        self.face_with(points, &uvs, normal, look);
    }

    pub fn face_with(&mut self, points: &[Vec3], uvs: &[[f32; 2]], normal: Vec3, look: Paint) {
        let first = self.positions.len() as u32;
        let normal = (self.place.rotation * normal).to_array();
        let tint = Color::srgb(look.tint[0], look.tint[1], look.tint[2]).to_linear().to_f32_array();
        for (point, uv) in points.iter().zip(uvs) {
            self.positions.push((self.place * *point).to_array());
            self.normals.push(normal);
            self.uvs.push(*uv);
            self.marks.push([look.stuff as i32 as f32, look.extra]);
            // En la transparencia va la altura, para la mugre de abajo.
            let up = (self.place * *point).y;
            self.colors.push([tint[0], tint[1], tint[2], up]);
        }
        for i in 1..points.len() as u32 - 1 {
            self.indices.extend([first, first + i, first + i + 1]);
        }
    }

    /// Caja entre dos esquinas, sin la cara de abajo.
    pub fn block(&mut self, low: Vec3, high: Vec3, look: Paint) {
        let size = high - low;
        if self.coarse && size.x.min(size.y) < SMALL {
            return;
        }
        if self.coarse && size.z < FLAT {
            // Lo que iba hundido en un hueco queda apoyado sobre la pared.
            let z = if (-0.4..0.02).contains(&high.z) { 0.02 } else { high.z };
            let p = |x: f32, y: f32| Vec3::new(x, y, z);
            return self.face(&[p(low.x, low.y), p(high.x, low.y), p(high.x, high.y), p(low.x, high.y)], look);
        }
        let p = |x: bool, y: bool, z: bool| {
            Vec3::new(if x { high.x } else { low.x }, if y { high.y } else { low.y }, if z { high.z } else { low.z })
        };
        let (f, t) = (false, true);
        self.face(&[p(f, f, t), p(t, f, t), p(t, t, t), p(f, t, t)], look);
        self.face(&[p(t, f, f), p(f, f, f), p(f, t, f), p(t, t, f)], look);
        self.face(&[p(t, f, t), p(t, f, f), p(t, t, f), p(t, t, t)], look);
        self.face(&[p(f, f, f), p(f, f, t), p(f, t, t), p(f, t, f)], look);
        self.face(&[p(f, t, t), p(t, t, t), p(t, t, f), p(f, t, f)], look);
    }

    /// Una viga recta entre dos puntos, con las cuatro caras largas y las puntas.
    pub fn beam(&mut self, from: Vec3, to: Vec3, across: Vec3, half: Vec2, look: Paint) {
        let way = (to - from).normalize_or(Vec3::Y);
        let side = (across - way * across.dot(way)).normalize_or(Vec3::X);
        let other = way.cross(side);
        let ring = |at: Vec3| {
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(u, v)| at + side * u * half.x + other * v * half.y)
        };
        let (a, b) = (ring(from), ring(to));
        if self.coarse {
            if half.max_element() * 2.0 >= SMALL {
                self.face(&[a[1], a[2], b[2], b[1]], look);
            }
            return;
        }
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.face(&[a[i], a[j], b[j], b[i]], look);
        }
        self.face(&[b[0], b[1], b[2], b[3]], look);
        self.face(&[a[3], a[2], a[1], a[0]], look);
    }

    /// Un cuerpo de revolución alrededor de Y: pares de radio y altura, de abajo hacia arriba.
    pub fn lathe(&mut self, at: Vec3, profile: &[(f32, f32)], sides: usize, look: Paint) {
        let sides = if self.coarse { sides.min(6) } else { sides };
        if self.coarse && profile.iter().all(|(radius, _)| *radius < 2.0 * SMALL) {
            return;
        }
        let spoke = |k: usize| Vec2::from_angle(std::f32::consts::TAU * k as f32 / sides as f32);
        let span = look.stuff.span();
        for pair in profile.windows(2) {
            let ((r0, y0), (r1, y1)) = (pair[0], pair[1]);
            for k in 0..sides {
                let (a, b) = (spoke(k), spoke(k + 1));
                let point = |s: Vec2, r: f32, y: f32| at + Vec3::new(s.x * r, y, -s.y * r);
                let mid = ((a + b) / 2.0).normalize();
                let normal = Vec3::new(mid.x * (y1 - y0), r0 - r1, -mid.y * (y1 - y0)).normalize_or(Vec3::Y);
                let points = [point(a, r0, y0), point(b, r0, y0), point(b, r1, y1), point(a, r1, y1)];
                let arc = |k: usize| k as f32 / sides as f32 * std::f32::consts::TAU * r0.max(r1) / span;
                let long = (Vec2::new(r0, y0) - Vec2::new(r1, y1)).length() / span;
                let uvs = [[arc(k), 0.0], [arc(k + 1), 0.0], [arc(k + 1), -long], [arc(k), -long]];
                self.face_with(&points, &uvs, normal, look);
            }
        }
    }

    pub fn mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.marks)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
            .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// Un hueco en una pared, en metros desde su esquina de abajo a la izquierda.
#[derive(Clone, Copy, Debug)]
pub struct Hole {
    pub low: Vec2,
    pub high: Vec2,
}

/// Una pared rectangular con huecos. Se corta en franjas verticales y cada una se saltea lo que está abierto.
pub fn wall(shape: &mut Shape, size: Vec2, holes: &[Hole], look: Paint) {
    let holes = if shape.coarse { &[] } else { holes };
    let mut cuts: Vec<f32> = holes.iter().flat_map(|hole| [hole.low.x, hole.high.x]).chain([0.0, size.x]).collect();
    cuts.retain(|&x| (0.0..=size.x).contains(&x));
    cuts.sort_by(f32::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    for pair in cuts.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let middle = (from + to) / 2.0;
        let mut open: Vec<_> = holes.iter().filter(|hole| (hole.low.x..hole.high.x).contains(&middle)).collect();
        open.sort_by(|a, b| a.low.y.total_cmp(&b.low.y));
        let mut floor = 0.0;
        for (low, high) in open.into_iter().map(|hole| (hole.low.y, hole.high.y)).chain([(size.y, size.y)]) {
            if low - floor > 1e-3 {
                let p = |x: f32, y: f32| Vec3::new(x, y, 0.0);
                shape.face(&[p(from, floor), p(to, floor), p(to, low), p(from, low)], look);
            }
            floor = f32::max(floor, high);
        }
    }
}
