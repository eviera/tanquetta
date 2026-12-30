use serde::Deserialize;

/// Un arma con sus municiones, leída de `assets/data/ammo`.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Weapon {
    pub name: String,
    /// Tiros por minuto.
    pub fire_rate: f64,
    /// Tiros por cargador, tambor o cinta.
    pub magazine: u32,
    /// Segundos que tarda el cambio de cargador.
    pub reload: f64,
    /// Una de cada tantas balas lleva trazadora.
    pub tracer_every: u32,
    /// Desvío típico de cada tiro respecto del eje del cañón, en milirradianes.
    pub dispersion: f64,
    /// Hasta dónde se calcula su tabla de tiro, en metros.
    #[serde(default = "usual_range")]
    pub table_range: f64,
    pub rounds: Vec<Round>,
}

fn usual_range() -> f64 {
    2000.0
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub name: String,
    pub kind: Kind,
    /// Kilogramos y metros.
    pub mass: f64,
    pub caliber: f64,
    /// Calibre del cañón, si el proyectil es más angosto y viaja dentro de un casquillo que se separa al salir.
    #[serde(default)]
    pub bore: Option<f64>,
    /// Velocidad en la boca, en m/s.
    pub muzzle_velocity: f64,
    /// Cuánto frena el aire respecto del proyectil estándar G1.
    pub form_factor: f64,
    /// Perforación publicada a 30°: (distancia en m, mm). La de las flechas y las cargas huecas, medida sobre su camino.
    pub penetration: Vec<(f64, f64)>,
    /// Gramos de explosivo.
    pub explosive: f64,
    /// Hasta qué distancia se ve la trazadora, en metros.
    pub tracer_range: Option<f64>,
    /// Segundos hasta autodestruirse: mínimo y máximo.
    pub self_destruct: Option<(f64, f64)>,
    /// Cargadores con que sale el tanque.
    pub magazines: u32,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Perforante maciza.
    Solid,
    /// Perforante con núcleo de tungsteno.
    TungstenCore,
    Explosive,
    /// Flecha larga y pesada, de tungsteno o uranio: atraviesa gastándose, y la inclinación casi no la desvía.
    Dart,
    /// Carga hueca: al tocar explota y un chorro de cobre perfora lo mismo a cualquier distancia.
    ShapedCharge,
}

impl Kind {
    /// Estalla contra lo primero que toca.
    pub fn explodes(self) -> bool {
        matches!(self, Self::Explosive | Self::ShapedCharge)
    }
}

impl Weapon {
    /// Cañón de 2 cm del Panzer II.
    pub fn kwk_30() -> Self {
        parse("kwk_30.ron", include_str!("../../../assets/data/ammo/kwk_30.ron"))
    }

    /// Ametralladora coaxial del Panzer II y del Tiger.
    pub fn mg_34() -> Self {
        parse("mg_34.ron", include_str!("../../../assets/data/ammo/mg_34.ron"))
    }

    /// Cañón de 88 mm del Tiger.
    pub fn kwk_36() -> Self {
        parse("kwk_36.ron", include_str!("../../../assets/data/ammo/kwk_36.ron"))
    }

    /// Cañón de 75 mm del Sherman.
    pub fn m3_75mm() -> Self {
        parse("m3_75mm.ron", include_str!("../../../assets/data/ammo/m3_75mm.ron"))
    }

    /// Ametralladora coaxial del Sherman.
    pub fn m1919a4() -> Self {
        parse("m1919a4.ron", include_str!("../../../assets/data/ammo/m1919a4.ron"))
    }

    /// Cañón de 120 mm del Abrams.
    pub fn m256_120mm() -> Self {
        parse("m256_120mm.ron", include_str!("../../../assets/data/ammo/m256_120mm.ron"))
    }

    /// Ametralladora coaxial del Abrams.
    pub fn m240() -> Self {
        parse("m240.ron", include_str!("../../../assets/data/ammo/m240.ron"))
    }

    pub fn round(&self, name: &str) -> Option<&Round> {
        self.rounds.iter().find(|round| round.name == name)
    }
}

impl Round {
    /// Ancho del cañón que la dispara, en metros.
    pub fn gun_caliber(&self) -> f64 {
        self.bore.unwrap_or(self.caliber)
    }

    /// Frenado del aire por unidad de densidad, coeficiente y velocidad al cuadrado, en m²/kg.
    pub(crate) fn drag_area_per_mass(&self) -> f64 {
        let area = std::f64::consts::PI * self.caliber * self.caliber / 4.0;
        0.5 * area * self.form_factor / self.mass
    }
}

fn parse(file: &str, text: &str) -> Weapon {
    ron::from_str(text).unwrap_or_else(|error| panic!("{file}: {error}"))
}
