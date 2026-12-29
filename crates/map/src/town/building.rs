//! Una casa: qué es, cuánto mide y de qué está hecha. Con esto alcanza para dibujarla, chocarla y marcarla en el mapa.

use common::Pair;
use glam::Vec2;

/// Rectángulo girado, visto desde arriba.
#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub at: Vec2,
    /// Mitad del largo sobre `along`, y mitad del otro lado.
    pub half: Vec2,
    pub along: Vec2,
}

impl Footprint {
    /// Un punto del mundo en los ejes del rectángulo.
    pub fn local(&self, at: Vec2) -> Vec2 {
        let way = at - self.at;
        Vec2::new(way.dot(self.along), way.dot(self.along.perp()))
    }

    pub fn world(&self, local: Vec2) -> Vec2 {
        self.at + self.along * local.x + self.along.perp() * local.y
    }

    pub fn corners(&self) -> [Vec2; 4] {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| self.world(self.half * Vec2::new(x, y)))
    }

    /// Distancia desde afuera; negativa si el punto está adentro.
    pub fn distance(&self, at: Vec2) -> f32 {
        let out = self.local(at).abs() - self.half;
        out.max(Vec2::ZERO).length() + out.max_element().min(0.0)
    }

    pub fn radius(&self) -> f32 {
        self.half.length()
    }

    /// Cuánto se meten uno en el otro; negativo si están separados. Es el menor de los cuatro ejes posibles.
    pub fn overlap(&self, other: &Self) -> f32 {
        let way = other.at - self.at;
        [self.along, self.along.perp(), other.along, other.along.perp()]
            .into_iter()
            .map(|axis| {
                let reach =
                    |rect: &Self| rect.half.x * rect.along.dot(axis).abs() + rect.half.y * rect.along.perp().dot(axis).abs();
                reach(self) + reach(other) - way.dot(axis).abs()
            })
            .fold(f32::INFINITY, f32::min)
    }

    /// En qué parte del camino entra un rayo, si lo toca antes de `length` metros.
    pub fn hit(&self, from: Vec2, way: Vec2, length: f32) -> Option<f32> {
        let (from, way) = (self.local(from), Vec2::new(way.dot(self.along), way.dot(self.along.perp())));
        let (mut enter, mut leave) = (0.0f32, length);
        for (start, step, half) in [(from.x, way.x, self.half.x), (from.y, way.y, self.half.y)] {
            if step.abs() < 1e-6 {
                if start.abs() > half {
                    return None;
                }
                continue;
            }
            let (a, b) = ((-half - start) / step, (half - start) / step);
            (enter, leave) = (enter.max(a.min(b)), leave.min(a.max(b)));
        }
        (enter <= leave).then_some(enter)
    }
}

/// Negocios, con el nombre que va en el cartel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trade {
    Cafe,
    Bakery,
    Grocer,
    Butcher,
    Tobacconist,
    Pharmacy,
    Ironmonger,
    Hotel,
    Tailor,
    Bookshop,
    Garage,
    Depot,
}

impl Trade {
    pub const ALL: [Self; 12] = [
        Self::Cafe,
        Self::Bakery,
        Self::Grocer,
        Self::Butcher,
        Self::Tobacconist,
        Self::Pharmacy,
        Self::Ironmonger,
        Self::Hotel,
        Self::Tailor,
        Self::Bookshop,
        Self::Garage,
        Self::Depot,
    ];

    /// Lo que dice el cartel. Están en este orden, de arriba abajo, en la imagen que hace `tools/textures/build_town.py`.
    pub fn sign(self) -> &'static str {
        match self {
            Self::Cafe => "CAFÉ DE LA PLACE",
            Self::Bakery => "BOULANGERIE",
            Self::Grocer => "ÉPICERIE",
            Self::Butcher => "BOUCHERIE",
            Self::Tobacconist => "TABAC",
            Self::Pharmacy => "PHARMACIE",
            Self::Ironmonger => "QUINCAILLERIE",
            Self::Hotel => "HÔTEL DU NORD",
            Self::Tailor => "TAILLEUR",
            Self::Bookshop => "LIBRAIRIE",
            Self::Garage => "GARAGE",
            Self::Depot => "ENTREPÔT",
        }
    }

    pub fn label(self) -> Pair {
        match self {
            Self::Cafe => ("café", "café"),
            Self::Bakery => ("bakery", "panadería"),
            Self::Grocer => ("grocer's", "almacén"),
            Self::Butcher => ("butcher's", "carnicería"),
            Self::Tobacconist => ("tobacconist's", "tabaquería"),
            Self::Pharmacy => ("pharmacy", "farmacia"),
            Self::Ironmonger => ("ironmonger's", "ferretería"),
            Self::Hotel => ("hotel", "hotel"),
            Self::Tailor => ("tailor's", "sastrería"),
            Self::Bookshop => ("bookshop", "librería"),
            Self::Garage => ("garage", "taller"),
            Self::Depot => ("warehouse", "depósito"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Vivienda del centro, pegada a las de al lado.
    House,
    /// Negocio abajo y vivienda arriba.
    Shop(Trade),
    /// Casa baja de las afueras.
    Cottage,
    /// Galpón de chacra, de piedra y madera.
    Barn,
    /// Depósito o taller, con portón y techo de chapa.
    Store(Trade),
    /// Cobertizo de los patios.
    Shed,
    TownHall,
    Church,
}

/// De qué son las paredes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Masonry {
    Plaster,
    OldPlaster,
    /// Piedra sin labrar.
    Rubble,
    /// Piedra cortada.
    Ashlar,
    Brick,
    /// Entramado de madera a la vista, a la manera de Normandía.
    Timber,
    Planks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Roof {
    /// A dos aguas, con la cumbrera a lo largo de la calle.
    Gable,
    /// A dos aguas, con el triángulo hacia la calle.
    GableFront,
    /// A cuatro aguas.
    Hip,
}

/// De qué es el techo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Tile,
    MossyTile,
    Slate,
    Iron,
}

#[derive(Clone, Debug)]
pub struct Building {
    pub purpose: Purpose,
    /// Centro de la planta.
    pub at: Vec2,
    /// Hacia la calle.
    pub front: Vec2,
    /// Metros de frente y de fondo.
    pub width: f32,
    pub depth: f32,
    pub floors: u32,
    pub masonry: Masonry,
    pub roof: Roof,
    pub cover: Cover,
    /// Pendiente del techo, como tangente.
    pub pitch: f32,
    /// Pegada a otra por la izquierda y por la derecha, mirándola desde la calle.
    pub joined: [bool; 2],
    pub seed: u32,
}

impl Building {
    /// A lo largo del frente. Con `front` y la vertical forma una terna derecha: X al costado, Y arriba, Z hacia la calle.
    pub fn along(&self) -> Vec2 {
        Vec2::new(self.front.y, -self.front.x)
    }

    pub fn footprint(&self) -> Footprint {
        Footprint { at: self.at, half: Vec2::new(self.width, self.depth) / 2.0, along: self.along() }
    }

    /// Altura de la planta baja y de las demás, en metros.
    pub fn storeys(&self) -> (f32, f32) {
        match self.purpose {
            Purpose::House => (3.1, 2.8),
            Purpose::Shop(_) => (3.5, 2.8),
            Purpose::Cottage => (2.7, 2.4),
            Purpose::Barn => (4.2, 2.6),
            Purpose::Store(_) => (4.8, 3.0),
            Purpose::Shed => (2.4, 2.4),
            Purpose::TownHall => (4.2, 3.6),
            Purpose::Church => (8.5, 0.0),
        }
    }

    /// Altura del borde del techo sobre el suelo.
    pub fn eaves(&self) -> f32 {
        let (ground, upper) = self.storeys();
        ground + upper * (self.floors.max(1) - 1) as f32
    }

    /// Medio ancho de lo que cubre cada agua del techo.
    pub fn slope_run(&self) -> f32 {
        let across = if self.roof == Roof::GableFront { self.width } else { self.depth };
        across / 2.0
    }

    /// Altura de la cumbrera.
    pub fn ridge(&self) -> f32 {
        self.eaves() + self.slope_run() * self.pitch
    }

    /// La torre de la iglesia: su planta y la altura de las paredes, sin la aguja.
    pub fn tower(&self) -> Option<(Footprint, f32)> {
        (self.purpose == Purpose::Church).then(|| {
            let side = 3.4;
            let at = self.at + self.front * (self.depth / 2.0 - side);
            (Footprint { at, half: Vec2::splat(side), along: self.along() }, 21.0)
        })
    }

    /// Qué tanto se ve prendida de noche, según lo que es.
    pub fn liveliness(&self) -> f32 {
        match self.purpose {
            Purpose::Shop(Trade::Cafe | Trade::Hotel) => 0.85,
            Purpose::Shop(_) => 0.55,
            Purpose::House | Purpose::Cottage => 0.45,
            Purpose::TownHall => 0.35,
            Purpose::Church => 0.5,
            Purpose::Barn | Purpose::Store(_) | Purpose::Shed => 0.12,
        }
    }
}
