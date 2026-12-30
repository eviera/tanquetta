//! Fichas de los tanques y del suelo, leídas de `assets/data`.

use avian3d::prelude::*;
use bevy::prelude::*;
use map::Model;
use serde::Deserialize;

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct TankSpec {
    pub model: Model,
    pub name: String,
    pub mass: f32,
    /// (y, z)
    pub center_of_mass: (f32, f32),
    pub inertia_box: (f32, f32, f32),
    pub track: TrackSpec,
    pub suspension: SuspensionSpec,
    pub engine: EngineSpec,
    pub gearbox: GearboxSpec,
    pub brake_force: f32,
    /// Cámara del jugador: altura del punto que mira y distancia, en metros.
    pub camera: (f32, f32),
    pub binoculars: BinocularsSpec,
    pub handling: HandlingSpec,
    pub turret: TurretSpec,
    pub hull: Vec<Prism>,
    pub tracks: Vec<Prism>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct TrackSpec {
    pub center_x: f32,
    pub width: f32,
    /// Largo de un eslabón.
    pub link_pitch: f32,
    /// Cuánto se quiebra en V el dibujo que deja en la arena; 0 es una barra recta.
    pub chevron: f32,
    pub contact_length: f32,
    pub mass: f32,
    pub wheels_z: Vec<f32>,
    pub wheel_radius: f32,
    /// Motriz y tensora: (y, z, radio exterior de la oruga, radio de la rueda). Cuál va adelante depende del tanque.
    pub sprocket: (f32, f32, f32, f32),
    pub idler: (f32, f32, f32, f32),
    /// Cuánto le cuesta rodar, comparada con una oruga de la época.
    #[serde(default = "usual")]
    pub drag: f32,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct SuspensionSpec {
    pub static_deflection: f32,
    pub bump_travel: f32,
    pub damping_ratio: f32,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct EngineSpec {
    pub torque: Vec<(f32, f32)>,
    pub idle_rpm: f32,
    pub max_rpm: f32,
    pub exhaust: Vec<ExhaustSpec>,
}

/// Boca de un caño de escape.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct ExhaustSpec {
    pub at: (f32, f32, f32),
    /// Hacia dónde sopla.
    pub toward: (f32, f32, f32),
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct GearboxSpec {
    /// Velocidad de cada marcha a máximas rpm, en km/h.
    pub forward: Vec<f32>,
    pub reverse: f32,
    pub efficiency: f32,
    /// Cuánto multiplica la fuerza al arrancar, si la caja tiene convertidor de par. Con embrague común, nada.
    #[serde(default = "usual")]
    pub converter: f32,
}

/// Multiplicador de lo que no cambia.
fn usual() -> f32 {
    1.0
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct HandlingSpec {
    /// Velocidad a campo traviesa con el stick a fondo, en km/h.
    pub top_speed: f32,
    /// m/s²
    pub acceleration: f32,
    pub coasting: f32,
    pub braking: f32,
    /// Grados por segundo.
    pub max_yaw_rate: f32,
    /// Grados por segundo cuadrado.
    pub yaw_acceleration: f32,
    pub max_lateral_acceleration: f32,
    /// Si gira en el lugar, con una oruga hacia adelante y la otra hacia atrás.
    #[serde(default)]
    pub pivots: bool,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct TurretSpec {
    pub pivot: (f32, f32, f32),
    /// Grados por segundo.
    pub traverse_speed: f32,
    pub elevation_speed: f32,
    /// Si al doblar el tanque la torreta sigue apuntando al mismo lugar, sin gastar su velocidad de giro.
    #[serde(default)]
    pub holds_aim: bool,
    /// Grados: mínima y máxima.
    pub elevation: (f32, f32),
    pub shape: Prism,
    pub gun_pivot: (f32, f32, f32),
    /// (x, largo, radio)
    pub barrel: (f32, f32, f32),
    /// Boca de la ametralladora coaxial, respecto del eje de elevación.
    #[serde(default)]
    pub coaxial: Option<(f32, f32, f32)>,
    #[serde(default)]
    pub sight: Option<SightSpec>,
}

/// Binoculares del comandante.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct BinocularsSpec {
    /// Campo aparente, en grados: el real es este dividido por el aumento.
    pub apparent: f32,
    /// Aumento menor y mayor, y con el que se empieza.
    pub zoom: (f32, f32),
    pub usual: f32,
    /// Alcance del telémetro láser, en metros, si tienen.
    #[serde(default)]
    pub laser: Option<f32>,
}

/// Mira del artillero.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct SightSpec {
    /// Respecto del eje de elevación.
    pub position: (f32, f32, f32),
    /// Campo de visión real, en grados.
    pub field: f32,
    /// Campo del aumento menor, si tiene dos.
    #[serde(default)]
    pub wide: Option<f32>,
    /// Hasta dónde llega la escala, en metros, y la de la ametralladora, si es más corta.
    pub max_range: f32,
    #[serde(default)]
    pub coaxial_range: Option<f32>,
    pub reticle: Reticle,
}

/// Cómo se le da la distancia a una mira.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reticle {
    /// Se pone en un disco, que baja la marca con la que se apunta. Alemanas, TZF 4 y TZF 9c.
    Dial,
    /// La retícula está fija y tiene una raya para cada distancia: se levanta el cañón hasta que la raya queda sobre el blanco.
    /// Estadounidense, M55 y M70F.
    Lines,
    /// La mide un láser y una computadora mueve el cañón: solo hay que poner la marca sobre el blanco. La del Abrams.
    Laser,
}

/// Prisma convexo: un perfil (y, z) extendido a lo ancho.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Prism {
    pub x: (f32, f32),
    pub profile: Vec<(f32, f32)>,
}

impl Prism {
    pub fn collider(&self) -> Collider {
        let points =
            self.profile.iter().flat_map(|&(y, z)| [Vec3::new(self.x.0, y, z), Vec3::new(self.x.1, y, z)]).collect::<Vec<_>>();
        Collider::convex_hull(&points).expect("perfil de choque inválido")
    }
}

#[derive(Resource, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Soil {
    pub grip: f32,
    pub side_grip: f32,
    pub shear_length: f32,
    pub rolling_resistance: f32,
    pub rolling_resistance_per_speed: f32,
}

impl Soil {
    pub fn load() -> Self {
        parse("terrain.ron", include_str!("../../../../assets/data/terrain.ron"))
    }
}

impl TankSpec {
    pub fn of(model: Model) -> Self {
        match model {
            Model::PanzerII => Self::panzer_ii(),
            Model::Tiger => Self::tiger(),
            Model::Sherman => Self::sherman(),
            Model::Abrams => Self::m1a2(),
        }
    }

    pub fn panzer_ii() -> Self {
        parse("panzer_ii_c.ron", include_str!("../../../../assets/data/tanks/panzer_ii_c.ron"))
    }

    pub fn tiger() -> Self {
        parse("tiger_e.ron", include_str!("../../../../assets/data/tanks/tiger_e.ron"))
    }

    pub fn sherman() -> Self {
        parse("sherman_m4a1.ron", include_str!("../../../../assets/data/tanks/sherman_m4a1.ron"))
    }

    pub fn m1a2() -> Self {
        parse("m1a2.ron", include_str!("../../../../assets/data/tanks/m1a2.ron"))
    }

    pub fn hull_collider(&self) -> Collider {
        compound(&self.hull)
    }

    pub fn tracks_collider(&self) -> Collider {
        compound(&self.tracks)
    }

    pub fn mass_properties(&self) -> impl Bundle {
        let (w, h, l) = self.inertia_box;
        let (y, z) = self.center_of_mass;
        let inertia = Vec3::new(h * h + l * l, w * w + l * l, w * w + h * h) * self.mass / 12.0;
        (
            Mass(self.mass),
            AngularInertia::new(inertia),
            CenterOfMass::new(0.0, y, z),
            NoAutoMass,
            NoAutoAngularInertia,
            NoAutoCenterOfMass,
        )
    }

    /// Largo del casco, sin el cañón.
    pub fn length(&self) -> f32 {
        let ends = self.hull.iter().flat_map(|prism| prism.profile.iter().map(|point| point.1.abs()));
        2.0 * ends.fold(0.0, f32::max)
    }

    /// Extremos de la oruga, el de adelante y el de atrás.
    pub fn track_ends(&self) -> [(f32, f32, f32, f32); 2] {
        let TrackSpec { sprocket, idler, .. } = self.track;
        if sprocket.1 < idler.1 { [sprocket, idler] } else { [idler, sprocket] }
    }

    /// Resistencia a girar sobre el eje vertical, en kg·m².
    pub fn yaw_inertia(&self) -> f32 {
        let (w, _, l) = self.inertia_box;
        (w * w + l * l) * self.mass / 12.0
    }

    /// Carga que soporta cada rueda con el tanque quieto en suelo plano, en newtons.
    pub fn wheel_load(&self) -> f32 {
        self.mass * crate::physics::GRAVITY / (2 * self.track.wheels_z.len()) as f32
    }

    /// Rigidez del resorte de cada rueda, en N/m.
    pub fn wheel_stiffness(&self) -> f32 {
        self.wheel_load() / self.suspension.static_deflection
    }

    /// Amortiguación de cada rueda, en N·s/m.
    pub fn wheel_damping(&self) -> f32 {
        let share = self.wheel_load() / crate::physics::GRAVITY;
        2.0 * self.suspension.damping_ratio * (self.wheel_stiffness() * share).sqrt()
    }
}

fn compound(prisms: &[Prism]) -> Collider {
    Collider::compound(prisms.iter().map(|prism| (Vec3::ZERO, Quat::IDENTITY, prism.collider())).collect())
}

fn parse<T: serde::de::DeserializeOwned>(file: &str, text: &str) -> T {
    ron::from_str(text).unwrap_or_else(|error| panic!("{file}: {error}"))
}
