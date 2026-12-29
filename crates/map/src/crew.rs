//! Las tripulaciones enemigas: cinco niveles, de la más verde a la mejor, y una que no pelea, para probar cosas con calma.

use std::{collections::BTreeMap, sync::OnceLock};

use common::Pair;
use serde::{Deserialize, Serialize};

use crate::Model;

/// Qué tan buena es la tripulación de un enemigo.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skill {
    /// Nunca dispara ni reacciona. Si es móvil, pasea igual.
    NoThreat,
    Rookie,
    Trained,
    #[default]
    Regular,
    Veteran,
    Elite,
}

/// Lo que sabe hacer una tripulación. Se explica en `assets/data/crews.ron`.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Crew {
    pub sight: f32,
    pub notice: f32,
    pub around: f32,
    pub memory: f32,
    pub radio: bool,
    pub reaction: f32,
    pub aim: f32,
    pub lay: f32,
    pub ranging: f32,
    pub lead: f32,
    pub correction: f32,
    pub loading: f32,
    pub picks_ammo: bool,
    pub faces: bool,
    pub hunts: bool,
    pub shifts: bool,
}

impl Crew {
    /// Metros a los que descubre, de día, a este tanque quieto y a la vista.
    pub fn spots(&self, target: Model) -> f32 {
        self.sight * target.sheet().conspicuous()
    }
}

impl Skill {
    pub const ALL: [Self; 6] = [Self::NoThreat, Self::Rookie, Self::Trained, Self::Regular, Self::Veteran, Self::Elite];

    pub fn label(self) -> Pair {
        match self {
            Self::NoThreat => ("No threat", "Inofensiva"),
            Self::Rookie => ("Rookie", "Novata"),
            Self::Trained => ("Trained", "Entrenada"),
            Self::Regular => ("Regular", "Regular"),
            Self::Veteran => ("Veteran", "Veterana"),
            Self::Elite => ("Elite", "Élite"),
        }
    }

    /// Lo que sabe hacer, si pelea.
    pub fn crew(self) -> Option<&'static Crew> {
        static CREWS: OnceLock<BTreeMap<Skill, Crew>> = OnceLock::new();
        let crews = CREWS.get_or_init(|| {
            ron::from_str(include_str!("../../../assets/data/crews.ron")).unwrap_or_else(|error| panic!("crews.ron: {error}"))
        });
        (self != Self::NoThreat).then(|| &crews[&self])
    }

    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada nivel es mejor que el anterior en todo lo que se mide.
    #[test]
    fn every_level_beats_the_one_below() {
        assert!(Skill::NoThreat.crew().is_none());
        for pair in Skill::ALL[1..].windows(2) {
            let (worse, better) = (pair[0].crew().unwrap(), pair[1].crew().unwrap());
            let grows = |of: fn(&Crew) -> f32| of(better) > of(worse);
            assert!(
                grows(|c| c.sight) && grows(|c| c.around) && grows(|c| c.memory) && grows(|c| c.lead) && grows(|c| c.correction)
            );
            let shrinks = |of: fn(&Crew) -> f32| of(better) < of(worse);
            assert!(shrinks(|c| c.notice) && shrinks(|c| c.reaction) && shrinks(|c| c.aim) && shrinks(|c| c.loading));
            assert!(shrinks(|c| c.lay) && shrinks(|c| c.ranging));
            for has in [|c: &Crew| c.radio, |c: &Crew| c.picks_ammo, |c: &Crew| c.faces, |c: &Crew| c.hunts, |c: &Crew| c.shifts]
            {
                assert!(has(better) >= has(worse), "{:?} perdió algo que {:?} sabía", pair[1], pair[0]);
            }
        }
    }
}
