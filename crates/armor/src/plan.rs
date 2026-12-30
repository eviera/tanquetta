use glam::DVec3;
use serde::Deserialize;

/// Placas, piezas internas y tripulantes de un tanque, leídos de `assets/data/armor`.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Armor {
    /// En orden: vale la primera que coincide.
    pub plates: Vec<Plate>,
    pub components: Vec<Component>,
    pub wear: Wear,
    /// Escotillas y aberturas por donde sale el fuego.
    pub hatches: Vec<Vent>,
    /// Paneles que se vuelan para que la munición arda hacia afuera, si tiene.
    #[serde(default)]
    pub panels: Vec<Vent>,
    /// Rejilla o tapa del motor.
    pub deck: Vent,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Plate {
    pub name: String,
    pub part: Part,
    #[serde(default)]
    pub face: Face,
    /// Franja de altura y de profundidad que ocupa, en metros.
    #[serde(default = "anywhere")]
    pub y: (f64, f64),
    #[serde(default = "anywhere")]
    pub z: (f64, f64),
    /// Espesor de cada chapa, de afuera hacia adentro, en milímetros.
    pub layers: Vec<f64>,
    /// Blindaje compuesto: a cuántos milímetros de acero equivale contra una carga hueca. Sin esto, vale lo de `layers`.
    #[serde(default)]
    pub shaped: Option<f64>,
}

impl Plate {
    /// Espesores que cuentan contra una clase de proyectil.
    pub(crate) fn against(&self, kind: ballistics::Kind) -> &[f64] {
        match &self.shaped {
            Some(thickness) if kind == ballistics::Kind::ShapedCharge => std::slice::from_ref(thickness),
            _ => &self.layers,
        }
    }
}

fn anywhere() -> (f64, f64) {
    (-100.0, 100.0)
}

/// Pieza del modelo que recibió el golpe.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Hull,
    Turret,
    Gun,
    Track,
    Wheel,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// Hacia dónde mira una placa.
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Face {
    #[default]
    Any,
    Front,
    Side,
    Rear,
    Top,
    Bottom,
}

impl Face {
    pub(crate) fn of(normal: DVec3) -> Self {
        // El frente fundido del Sherman llega a 55° de la vertical y sigue siendo frente: techo es más de 67°.
        if normal.y > 0.92 {
            Self::Top
        } else if normal.y < -0.80 {
            Self::Bottom
        } else if normal.x.abs() > normal.z.abs() {
            Self::Side
        } else if normal.z < 0.0 {
            Self::Front
        } else {
            Self::Rear
        }
    }
}

/// A qué va fija una pieza. Las de la torreta giran con ella y se miden desde su eje.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mount {
    Hull,
    Turret,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Vent {
    pub mount: Mount,
    pub at: (f64, f64, f64),
}

/// Pieza o tripulante que se puede dañar: una caja.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub name: String,
    pub kind: Kind,
    pub mount: Mount,
    pub center: (f64, f64, f64),
    /// Medidas totales, en metros.
    pub size: (f64, f64, f64),
    /// Energía que la inutiliza, en kilojoules.
    pub toughness: f64,
    /// Puntos de integridad que se pierden al inutilizarla.
    pub weight: f64,
    /// Está afuera del blindaje: se daña sin perforar.
    #[serde(default)]
    pub exposed: bool,
    /// Munición detrás de puertas blindadas y con paneles que se vuelan: si arde, el fuego sale para afuera.
    #[serde(default)]
    pub vented: bool,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Crew,
    Ammo,
    Fuel,
    Engine,
    Transmission,
    Gun,
    TurretRing,
    Optics,
    Radio,
    Track(Side),
}

/// Integridad que cuesta cada resultado, en puntos, para un impacto de 30 kJ.
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Wear {
    pub ricochet: f64,
    pub stopped: f64,
    pub partial: f64,
    pub penetrated: f64,
    pub burst: f64,
}

impl Armor {
    pub fn tiger() -> Self {
        parse("tiger_e.ron", include_str!("../../../assets/data/armor/tiger_e.ron"))
    }

    pub fn sherman() -> Self {
        parse("sherman_m4a1.ron", include_str!("../../../assets/data/armor/sherman_m4a1.ron"))
    }

    pub fn panzer_ii() -> Self {
        parse("panzer_ii_c.ron", include_str!("../../../assets/data/armor/panzer_ii_c.ron"))
    }

    pub fn m1a2() -> Self {
        parse("m1a2.ron", include_str!("../../../assets/data/armor/m1a2.ron"))
    }

    /// El mismo tanque sin munición para el cañón: los estantes vacíos no arden ni explotan.
    pub fn without_ammunition(mut self) -> Self {
        self.components.retain(|component| component.kind != Kind::Ammo);
        self
    }

    /// La chapa más fina del casco y de la torreta hacia un lado, en milímetros. Es lo que mira quien calcula un peligro.
    pub fn thinnest(&self, face: Face) -> f64 {
        let plates = self.plates.iter().filter(|plate| matches!(plate.part, Part::Hull | Part::Turret) && plate.face == face);
        plates.map(|plate| plate.layers.iter().sum()).fold(f64::INFINITY, f64::min)
    }

    /// Placa que corresponde a un punto. `point` y `normal` van en los ejes de la pieza: casco o torreta.
    pub fn plate(&self, part: Part, point: DVec3, normal: DVec3) -> Option<&Plate> {
        let face = Face::of(normal);
        let within = |range: (f64, f64), value: f64| (range.0..=range.1).contains(&value);
        self.plates.iter().find(|plate| {
            plate.part == part
                && (plate.face == Face::Any || plate.face == face)
                && within(plate.y, point.y)
                && within(plate.z, point.z)
        })
    }
}

impl Component {
    pub(crate) fn center(&self) -> DVec3 {
        self.center.into()
    }

    pub(crate) fn half(&self) -> DVec3 {
        DVec3::from(self.size) / 2.0
    }

    /// Distancia desde un punto hasta la caja; 0 si está adentro.
    pub(crate) fn distance(&self, point: DVec3) -> f64 {
        ((point - self.center()).abs() - self.half()).max(DVec3::ZERO).length()
    }

    /// Distancia a la que un rayo entra en la caja.
    pub(crate) fn entry(&self, origin: DVec3, direction: DVec3) -> Option<f64> {
        let inverse = direction.recip();
        let a = (self.center() - self.half() - origin) * inverse;
        let b = (self.center() + self.half() - origin) * inverse;
        let near = a.min(b).max_element().max(0.0);
        (near <= a.max(b).min_element()).then_some(near)
    }
}

fn parse(file: &str, text: &str) -> Armor {
    ron::from_str(text).unwrap_or_else(|error| panic!("{file}: {error}"))
}
