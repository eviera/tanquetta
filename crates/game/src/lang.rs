//! Idioma de los textos: inglés o español. Se elige en la configuración y se recuerda para la próxima.
//!
//! Cada texto se escribe en el lugar donde se usa, en los dos idiomas: `lang.of(("Range", "Distancia"))`. Los nombres de las chapas y
//! de las piezas de los tanques están en español en los datos, y acá está su traducción.

use std::path::PathBuf;

use bevy::prelude::*;

use crate::prefs;

/// Un texto en inglés y en español.
pub type Pair = (&'static str, &'static str);

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    English,
    Spanish,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::English, Self::Spanish];

    /// El que corresponde de los dos.
    pub fn of<T>(self, (english, spanish): (T, T)) -> T {
        match self {
            Self::English => english,
            Self::Spanish => spanish,
        }
    }

    pub fn code(self) -> &'static str {
        self.of(("en", "es"))
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|lang| lang.code() == code)
    }

    /// Nombre de una chapa, una pieza o un tripulante.
    pub fn part(self, name: &str) -> &str {
        if self == Self::Spanish {
            return name;
        }
        PARTS.iter().find(|(_, spanish)| *spanish == name).map_or(name, |(english, _)| english)
    }
}

const PARTS: [Pair; 42] = [
    ("exterior", "exterior"),
    ("front", "frente"),
    ("upper front", "frente superior"),
    ("lower front", "frente inferior"),
    ("side", "costado"),
    ("rear", "parte trasera"),
    ("hull roof", "techo del casco"),
    ("engine deck", "tapa del motor"),
    ("floor", "piso"),
    ("turret", "torreta"),
    ("turret front", "frente de la torreta"),
    ("turret side", "costado de la torreta"),
    ("turret rear", "parte trasera de la torreta"),
    ("turret roof", "techo de la torreta"),
    ("gun", "cañón"),
    ("mantlet", "mantelete"),
    ("track", "oruga"),
    ("wheel", "rueda"),
    ("driver", "conductor"),
    ("assistant driver", "ayudante"),
    ("radio operator", "radioperador"),
    ("commander", "comandante"),
    ("gunner", "artillero"),
    ("loader", "cargador"),
    ("ammunition", "munición"),
    ("left ammo rack", "munición izquierda"),
    ("right ammo rack", "munición derecha"),
    ("floor ammo rack", "munición del piso"),
    ("fuel tank", "tanque de nafta"),
    ("left fuel tank", "tanque de nafta izquierdo"),
    ("right fuel tank", "tanque de nafta derecho"),
    ("engine", "motor"),
    ("engine grille", "rejilla del motor"),
    ("transmission", "transmisión"),
    ("gun barrel", "tubo del cañón"),
    ("gun breech", "cierre del cañón"),
    ("turret ring", "anillo de la torreta"),
    ("radio", "radio"),
    ("gunner's periscope", "periscopio del artillero"),
    ("drivers' periscopes", "periscopios del conductor"),
    ("left track", "oruga izquierda"),
    ("right track", "oruga derecha"),
];

/// Dónde se recuerda el idioma. Las capturas no lo leen ni lo guardan.
#[derive(Resource)]
struct Saved(Option<PathBuf>);

pub struct LangPlugin {
    /// Idioma pedido por la línea de comandos: `en` o `es`.
    pub forced: Option<String>,
    pub remember: bool,
}

impl Plugin for LangPlugin {
    fn build(&self, app: &mut App) {
        let file = self.remember.then(|| prefs::file("idioma.txt")).flatten();
        let code = self.forced.clone().or_else(|| prefs::read(file.as_deref()));
        app.insert_resource(code.and_then(|code| Lang::from_code(&code)).unwrap_or_default())
            .insert_resource(Saved(file))
            .add_systems(PostUpdate, save.run_if(resource_changed::<Lang>.and_then(not(resource_added::<Lang>))));
    }
}

fn save(lang: Res<Lang>, file: Res<Saved>) {
    prefs::write(file.0.as_deref(), lang.code());
}

#[cfg(test)]
mod tests {
    use armor::Armor;

    use super::*;

    /// Todas las chapas y piezas de los tanques tienen su nombre en inglés, y no hay traducciones de más.
    #[test]
    fn every_part_of_the_tanks_is_translated() {
        let mut names: Vec<String> = vec!["exterior".into()];
        for armor in [Armor::panzer_ii(), Armor::sherman()] {
            names.extend(armor.plates.iter().map(|plate| plate.name.clone()));
            names.extend(armor.components.iter().map(|component| component.name.clone()));
        }
        for name in &names {
            assert!(PARTS.iter().any(|(_, spanish)| spanish == name), "falta traducir «{name}»");
        }
        for (_, spanish) in PARTS {
            assert!(names.iter().any(|name| name == spanish), "ya no se usa «{spanish}»");
        }
        assert_eq!((Lang::English.part("costado"), Lang::Spanish.part("costado")), ("side", "costado"));
    }

    #[test]
    fn it_starts_in_english_and_remembers_the_choice() {
        assert_eq!(Lang::default(), Lang::English);
        assert!(Lang::ALL.into_iter().all(|lang| Lang::from_code(lang.code()) == Some(lang)));
        let file = std::env::temp_dir().join(format!("tanquetta-idioma-{}/idioma.txt", std::process::id()));
        prefs::write(Some(&file), "es");
        assert_eq!(prefs::read(Some(&file)).as_deref(), Some("es"));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
