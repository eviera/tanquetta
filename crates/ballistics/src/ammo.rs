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
    pub rounds: Vec<Round>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub name: String,
    pub kind: Kind,
    /// Kilogramos y metros.
    pub mass: f64,
    pub caliber: f64,
    /// Velocidad en la boca, en m/s.
    pub muzzle_velocity: f64,
    /// Cuánto frena el aire respecto del proyectil estándar G1.
    pub form_factor: f64,
    /// Perforación publicada a 30°: (distancia en m, mm).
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
}

impl Weapon {
    /// Cañón de 2 cm del Panzer II.
    pub fn kwk_30() -> Self {
        parse("kwk_30.ron", include_str!("../../../assets/data/ammo/kwk_30.ron"))
    }

    /// Ametralladora coaxial del Panzer II.
    pub fn mg_34() -> Self {
        parse("mg_34.ron", include_str!("../../../assets/data/ammo/mg_34.ron"))
    }

    /// Cañón de 75 mm del Sherman.
    pub fn m3_75mm() -> Self {
        parse("m3_75mm.ron", include_str!("../../../assets/data/ammo/m3_75mm.ron"))
    }

    /// Ametralladora coaxial del Sherman.
    pub fn m1919a4() -> Self {
        parse("m1919a4.ron", include_str!("../../../assets/data/ammo/m1919a4.ron"))
    }

    pub fn round(&self, name: &str) -> Option<&Round> {
        self.rounds.iter().find(|round| round.name == name)
    }
}

impl Round {
    /// Frenado del aire por unidad de densidad, coeficiente y velocidad al cuadrado, en m²/kg.
    pub(crate) fn drag_area_per_mass(&self) -> f64 {
        let area = std::f64::consts::PI * self.caliber * self.caliber / 4.0;
        0.5 * area * self.form_factor / self.mass
    }
}

fn parse(file: &str, text: &str) -> Weapon {
    ron::from_str(text).unwrap_or_else(|error| panic!("{file}: {error}"))
}
