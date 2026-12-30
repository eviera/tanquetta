//! Lo que dice el comandante: en qué idioma, con qué partes grabadas y cómo se traduce.
//!
//! Las grabaciones están cortadas en partes (qué tanque, a qué hora, a qué distancia) que se unen en el momento. Qué dice cada una y
//! en qué segundo está sale de `assets/audio/commander_*.ron`, que escribe `tools/audio/build_commander.py`.

use std::{collections::BTreeMap, sync::OnceLock};

use map::Model;

use crate::{damage::faults::Fault, lang::Lang};

/// Metros en una yarda.
const YARD: f32 = 0.9144;
/// Las distancias que se dicen a ojo. Más finas de cerca, donde importa.
const ROUGH: [u32; 19] = [50, 100, 150, 200, 250, 300, 400, 500, 600, 700, 800, 900, 1000, 1200, 1400, 1600, 1800, 2000, 2500];

/// Voces grabadas de cada idioma: en cada partida habla una.
const GERMAN: [Voice; 2] = [Voice("german_1"), Voice("german_2")];
const ENGLISH: [Voice; 2] = [Voice("english_1"), Voice("english_2")];

/// Idioma de la tripulación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tongue {
    German,
    English,
}

impl Tongue {
    pub fn of(model: Model) -> Self {
        match model {
            Model::PanzerII | Model::Tiger => Self::German,
            Model::Sherman | Model::Abrams => Self::English,
        }
    }

    pub fn voices(self) -> [Voice; 2] {
        match self {
            Self::German => GERMAN,
            Self::English => ENGLISH,
        }
    }

    /// Si el jugador ya lo entiende.
    fn is(self, lang: Lang) -> bool {
        self == Self::English && lang == Lang::English
    }
}

/// Una distancia como se dice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distance {
    Meters(u32),
    /// El Sherman habla en yardas, como la escala de su mira.
    Yards(u32),
}

impl Distance {
    /// La de un tanque que está a `meters`. A ojo se redondea bastante; el láser del Abrams la da de a 50 metros.
    pub fn tell(model: Model, meters: f32) -> Self {
        let near = |value: f32| {
            let gap = |&round: &u32| (value / round as f32).max(round as f32 / value.max(1.0));
            ROUGH.into_iter().min_by(|a, b| gap(a).total_cmp(&gap(b))).unwrap_or(50)
        };
        match model {
            Model::Sherman => Self::Yards(near(meters / YARD)),
            Model::Abrams => {
                let step = if meters < 1025.0 { 50.0 } else { 100.0 };
                Self::Meters(((meters / step).round() * step).clamp(50.0, 2500.0) as u32)
            }
            Model::PanzerII | Model::Tiger => Self::Meters(near(meters)),
        }
    }

    fn part(self) -> String {
        match self {
            Self::Meters(n) => format!("meters_{n}"),
            Self::Yards(n) => format!("yards_{n}"),
        }
    }

    fn written(self, lang: Lang) -> String {
        match self {
            Self::Meters(n) => lang.of((format!("{n} meters"), format!("{n} metros"))),
            Self::Yards(n) => {
                let meters = (n as f32 * YARD / 10.0).round() as u32 * 10;
                lang.of((format!("{n} yards ({meters} m)"), format!("{meters} metros ({n} yardas)")))
            }
        }
    }
}

/// Un grito. Las horas son las del reloj: las 12, adelante del casco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// Uno o varios tanques juntos. Sin modelo, son de distintas clases.
    Tanks {
        model: Option<Model>,
        count: usize,
        hour: u32,
        distance: Distance,
    },
    /// Les tiran desde donde no veía a nadie.
    UnderFire {
        hour: u32,
    },
    Nothing,
    /// Se rompió algo del propio tanque, o hirieron a alguien.
    Lost(Fault),
    /// Ya funciona de nuevo.
    Fixed,
    Burning,
}

impl Call {
    /// Las partes grabadas que lo forman.
    pub fn parts(self) -> Vec<String> {
        match self {
            Self::Tanks { model, count, hour, distance } => {
                let who = model.map_or("tanks".into(), |model| format!("{model:?}"));
                vec![format!("{who}_{}", count.clamp(1, 4)), format!("hour_{hour}"), distance.part()]
            }
            Self::UnderFire { hour } => vec!["fire".into(), format!("hour_{hour}")],
            Self::Nothing => vec!["nothing".into()],
            Self::Lost(fault) => vec![
                match fault {
                    Fault::Track(_) => "lost_track",
                    Fault::Engine => "lost_engine",
                    Fault::Transmission => "lost_transmission",
                    Fault::Gun => "lost_gun",
                    Fault::Turret => "lost_turret",
                    Fault::Sight => "lost_sight",
                    Fault::Driver => "hurt_driver",
                    Fault::Gunner => "hurt_gunner",
                    Fault::Loader => "hurt_loader",
                }
                .into(),
            ],
            Self::Fixed => vec!["fixed".into()],
            Self::Burning => vec!["burning".into()],
        }
    }

    /// Lo que se lee abajo de lo que gritó. Si ya está en el idioma del jugador, solo hace falta para pasar las yardas a metros.
    pub fn translation(self, tongue: Tongue, lang: Lang) -> Option<String> {
        if tongue.is(lang) && !matches!(self, Self::Tanks { distance: Distance::Yards(_), .. }) {
            return None;
        }
        Some(match self {
            Self::Tanks { model, count, hour, distance } => {
                let name = model.map(|model| model.sheet().short.as_str());
                let who = match (count, name) {
                    (..=1, name) => name.unwrap_or(lang.of(("Tank", "Tanque"))).into(),
                    (2 | 3, Some(name)) => format!("{count} {name}"),
                    (2 | 3, None) => format!("{count} {}", lang.of(("tanks", "tanques"))),
                    (_, name) => {
                        format!("{} {}", lang.of(("Several", "Varios")), name.unwrap_or(lang.of(("tanks", "tanques"))))
                    }
                };
                format!("{who}, {}, {}", o_clock(hour, lang), distance.written(lang))
            }
            Self::UnderFire { hour } => {
                let at = o_clock(hour, lang);
                lang.of((format!("They're firing at us, {at}!"), format!("¡Nos tiran, {at}!")))
            }
            Self::Nothing => lang.of(("Nothing in sight", "No se ve nada")).into(),
            Self::Lost(fault) => lang
                .of(match fault {
                    Fault::Track(_) => ("We lost a track!", "¡Se cortó una oruga!"),
                    Fault::Engine => ("The engine's dead!", "¡Se rompió el motor!"),
                    Fault::Transmission => ("The transmission's gone!", "¡Se rompió la transmisión!"),
                    Fault::Gun => ("The main gun's out!", "¡El cañón no funciona!"),
                    Fault::Turret => ("The turret's jammed!", "¡Se trabó la torreta!"),
                    Fault::Sight => ("The gunsight's broken!", "¡Se rompió la mira!"),
                    Fault::Driver => ("The driver's hit!", "¡Hirieron al conductor!"),
                    Fault::Gunner => ("The gunner's hit!", "¡Hirieron al artillero!"),
                    Fault::Loader => ("The loader's hit!", "¡Hirieron al cargador!"),
                })
                .into(),
            Self::Fixed => lang.of(("Back in action!", "¡Ya funciona de nuevo!")).into(),
            Self::Burning => lang.of(("We're on fire!", "¡Nos incendiamos!")).into(),
        })
    }
}

fn o_clock(hour: u32, lang: Lang) -> String {
    lang.of((format!("{hour} o'clock"), format!("a la{} {hour}", if hour == 1 { "" } else { "s" })))
}

/// Lo que dice una parte y dónde está cada una de sus tomas: segundo en el que empieza y duración.
type Part = (String, Vec<(f32, f32)>);

/// Una de las voces, por el nombre de su archivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Voice(&'static str);

impl Voice {
    pub fn file(self) -> String {
        format!("audio/commander_{}.ogg", self.0)
    }

    fn parts(self) -> &'static BTreeMap<String, Part> {
        type Index = OnceLock<BTreeMap<String, Part>>;
        static INDEX: [Index; 4] = [const { Index::new() }; 4];
        let (i, text) = match self.0 {
            "german_1" => (0, include_str!("../../../../assets/audio/commander_german_1.ron")),
            "german_2" => (1, include_str!("../../../../assets/audio/commander_german_2.ron")),
            "english_1" => (2, include_str!("../../../../assets/audio/commander_english_1.ron")),
            _ => (3, include_str!("../../../../assets/audio/commander_english_2.ron")),
        };
        INDEX[i].get_or_init(|| ron::from_str(text).unwrap_or_else(|error| panic!("commander_{}.ron: {error}", self.0)))
    }

    /// Lo que grita, y qué pedazos de la grabación suenan. `pick` elige una toma cuando hay varias: recibe cuántas son.
    pub fn say(self, call: Call, mut pick: impl FnMut(usize) -> usize) -> (String, Vec<(f32, f32)>) {
        let parts = call.parts().into_iter().filter_map(|key| self.parts().get(&key));
        let (words, takes): (Vec<_>, Vec<_>) = parts.map(|(text, takes)| (text.as_str(), takes[pick(takes.len())])).unzip();
        (words.join(" "), takes)
    }
}

#[cfg(test)]
mod tests {
    use bevy::{
        audio::{AudioSource, Decodable, Source},
        prelude::*,
    };

    use super::*;

    const HOURS: std::ops::RangeInclusive<u32> = 1..=12;

    /// Todo lo que cada tripulación puede llegar a decir está grabado en sus dos voces.
    #[test]
    fn everything_it_can_say_is_recorded() {
        for own in Model::ALL {
            for voice in Tongue::of(own).voices() {
                let check = |call: Call| {
                    for part in call.parts() {
                        assert!(voice.parts().contains_key(&part), "a {voice:?} le falta {part}");
                    }
                    let (_, takes) = voice.say(call, |count| count - 1);
                    assert!(takes.iter().all(|&(at, long)| at >= 0.0 && (0.15..3.0).contains(&long)), "{call:?}: {takes:?}");
                };
                for hour in HOURS {
                    check(Call::UnderFire { hour });
                    for model in Model::ALL.into_iter().map(Some).chain([None]) {
                        for count in if model.is_some() { 1..=6 } else { 2..=6 } {
                            check(Call::Tanks { model, count, hour, distance: Distance::tell(own, 700.0) });
                        }
                    }
                }
                for meters in (1..4000).step_by(7) {
                    let distance = Distance::tell(own, meters as f32);
                    check(Call::Tanks { model: Some(own), count: 1, hour: 12, distance });
                }
                check(Call::Nothing);
                check(Call::Fixed);
                check(Call::Burning);
                use Fault::*;
                for fault in [Track(armor::Side::Left), Engine, Transmission, Gun, Turret, Sight, Driver, Gunner, Loader] {
                    check(Call::Lost(fault));
                }
                let path = format!("{}/../../assets/{}", env!("CARGO_MANIFEST_DIR"), voice.file());
                let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
                let decoder = AudioSource { bytes: bytes.into() }.decoder();
                let rate = decoder.sample_rate().get() as f32;
                let samples: Vec<f32> = decoder.collect();
                // Cada pedazo está adentro de la grabación, y ahí se oye algo.
                for (part, (_, takes)) in voice.parts() {
                    for &(at, long) in takes {
                        let piece = samples.get((at * rate) as usize..((at + long) * rate) as usize).unwrap_or(&[]);
                        let power = piece.iter().map(|x| x * x).sum::<f32>() / piece.len().max(1) as f32;
                        assert!((0.1..0.3).contains(&power.sqrt()), "{voice:?}: {part} suena a {}", power.sqrt());
                    }
                }
            }
        }
    }

    #[test]
    fn shouts_are_in_the_language_of_the_crew_and_translated() {
        let sherman = |own| Call::Tanks { model: Some(Model::Sherman), count: 1, hour: 11, distance: Distance::tell(own, 890.0) };
        let shout = |own, call| Tongue::of(own).voices()[0].say(call, |_| 0).0;
        assert_eq!(shout(Model::Tiger, sherman(Model::Tiger)), "Sherman! Elf Uhr! Neunhundert Meter!");
        assert_eq!(shout(Model::Abrams, sherman(Model::Abrams)), "Sherman! Eleven o'clock! Nine hundred meters!");
        assert_eq!(shout(Model::Sherman, sherman(Model::Sherman)), "Sherman! Eleven o'clock! One thousand yards!");

        let read = |own, lang| sherman(own).translation(Tongue::of(own), lang);
        assert_eq!(read(Model::Tiger, Lang::Spanish).as_deref(), Some("Sherman, a las 11, 900 metros"));
        assert_eq!(read(Model::Tiger, Lang::English).as_deref(), Some("Sherman, 11 o'clock, 900 meters"));
        assert_eq!(read(Model::Sherman, Lang::Spanish).as_deref(), Some("Sherman, a las 11, 910 metros (1000 yardas)"));
        // Lo que ya se entiende no se repite.
        assert_eq!(read(Model::Abrams, Lang::English), None);
        let fire = Call::UnderFire { hour: 1 }.translation(Tongue::German, Lang::Spanish);
        assert_eq!(fire.as_deref(), Some("¡Nos tiran, a la 1!"));
    }

    #[test]
    fn distances_are_rounded_like_people_do() {
        let told = |own, meters| Distance::tell(own, meters);
        assert_eq!(told(Model::Tiger, 0.0), Distance::Meters(50));
        assert_eq!(told(Model::Tiger, 928.0), Distance::Meters(900));
        assert_eq!(told(Model::PanzerII, 217.0), Distance::Meters(200));
        assert_eq!(told(Model::Tiger, 9000.0), Distance::Meters(2500));
        assert_eq!(told(Model::Abrams, 928.0), Distance::Meters(950));
        assert_eq!(told(Model::Abrams, 1330.0), Distance::Meters(1300));
        assert_eq!(told(Model::Sherman, 550.0), Distance::Yards(600));
    }
}
