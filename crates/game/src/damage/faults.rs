//! Averías: qué deja de funcionar cuando se rompe una pieza o hieren a un tripulante, y cómo se arregla.
//!
//! Lo que se rompe deja de andar y lo que está dañado rinde menos (`Fitness`). Vale para todos los tanques. La tripulación del jugador,
//! además, repara: es una licencia de juego, porque de verdad una oruga cortada llevaba horas y un tubo perforado no se arreglaba. Lo
//! reparado queda a medias y se vuelve a romper más fácil. El lugar de un herido lo toma otro, que lo hace peor. Los enemigos no reparan:
//! dejarlos quietos es una de las maneras de ganarles.

use armor::{Armor, Condition, Kind, Mount, Side};
use bevy::prelude::*;

use super::{Damage, Dying};
use crate::{
    lang::Lang,
    vehicle::{Fitness, VehicleState},
};

/// Cómo queda una pieza reparada, de 0 a 1. ESTIMADO, como todo lo que sigue.
const PATCHED: f64 = 0.5;
/// Rapidez de un reemplazante en el puesto del herido.
const STAND_IN: f32 = 0.65;
/// Rapidez para reparar cuando queda un solo tripulante; con todos sanos es 1.
const ALONE: f32 = 0.5;
/// Lo más rápido que se puede mover, en m/s y en rad/s, mientras se arregla algo por afuera.
const STILL: (f32, f32) = (0.3, 0.08);

/// Lo que puede fallar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Track(Side),
    Engine,
    Transmission,
    Gun,
    Turret,
    Sight,
    Driver,
    /// El que apunta: en los tanques chicos, el comandante.
    Gunner,
    Loader,
}

impl Fault {
    /// Segundos que lleva arreglarlo, o que otro tome el puesto.
    fn takes(self, exposed: bool) -> f32 {
        match self {
            Self::Track(_) => 25.0,
            Self::Engine => 22.0,
            Self::Transmission => 25.0,
            // El tubo, más que el cierre.
            Self::Gun => 18.0 + 10.0 * exposed as u32 as f32,
            Self::Turret => 16.0,
            // Llevaban vidrios de repuesto.
            Self::Sight => 10.0,
            Self::Driver | Self::Gunner => 7.0,
            Self::Loader => 5.0,
        }
    }

    /// Hay que bajarse a arreglarlo.
    fn outside(self) -> bool {
        matches!(self, Self::Track(_))
    }

    pub fn wound(self) -> bool {
        matches!(self, Self::Driver | Self::Gunner | Self::Loader)
    }
}

/// Qué falla si se pierde una pieza. `None` si no cambia nada: la radio, el visor del conductor.
fn fault_of(armor: &Armor, index: usize) -> Option<Fault> {
    let part = &armor.components[index];
    let carries = |name: &str| armor.components.iter().any(|part| part.name == name);
    Some(match part.kind {
        Kind::Track(side) => Fault::Track(side),
        Kind::Engine if !part.exposed => Fault::Engine,
        Kind::Transmission => Fault::Transmission,
        Kind::Gun => Fault::Gun,
        Kind::TurretRing => Fault::Turret,
        Kind::Optics if part.mount == Mount::Turret && part.name.contains("artillero") => Fault::Sight,
        Kind::Crew => match part.name.as_str() {
            "conductor" => Fault::Driver,
            "artillero" => Fault::Gunner,
            "comandante" if !carries("artillero") => Fault::Gunner,
            "cargador" => Fault::Loader,
            "radioperador" if !carries("cargador") => Fault::Loader,
            _ => return None,
        },
        _ => return None,
    })
}

/// Un arreglo en curso.
#[derive(Clone, Debug)]
pub struct Job {
    pub fault: Fault,
    part: usize,
    /// Segundos que faltan, y los que llevaba entero.
    left: f32,
    total: f32,
    /// Está parado porque el tanque se mueve.
    pub held: bool,
}

impl Job {
    pub fn progress(&self) -> f32 {
        (1.0 - self.left / self.total).clamp(0.0, 1.0)
    }

    /// Qué pasa, para mostrar.
    pub fn label(&self, armor: &Armor, lang: Lang) -> String {
        let name = lang.part(&armor.components[self.part].name);
        let fixed = match self.fault {
            Fault::Track(Side::Left) => ("Left track broken", "Oruga izquierda cortada"),
            Fault::Track(Side::Right) => ("Right track broken", "Oruga derecha cortada"),
            Fault::Engine => ("Engine dead", "Motor roto"),
            Fault::Transmission => ("Transmission broken", "Transmisión rota"),
            Fault::Gun => ("Gun out of action", "Cañón roto"),
            Fault::Turret => ("Turret jammed", "Torreta trabada"),
            Fault::Sight => ("Gunsight broken", "Mira rota"),
            Fault::Driver | Fault::Gunner | Fault::Loader => {
                let mut name = name.to_string();
                name[..1].make_ascii_uppercase();
                return lang.of((format!("{name} wounded"), format!("{name} herido")));
            }
        };
        lang.of(fixed).into()
    }

    /// Segundos que faltan, para mostrar.
    pub fn seconds(&self) -> u32 {
        self.left.ceil() as u32
    }
}

/// La tripulación de este tanque arregla lo que se rompe.
#[derive(Component, Default)]
pub struct Repairs {
    pub jobs: Vec<Job>,
    /// Heridos que ya tienen quien los reemplace, por su lugar en `Armor::components`.
    covered: Vec<usize>,
}

/// Algo se rompió o volvió a funcionar en un tanque que se repara.
#[derive(Message, Clone, Copy, Debug)]
pub struct FaultNews {
    pub tank: Entity,
    pub fault: Fault,
    pub fixed: bool,
}

impl Repairs {
    /// Anota lo nuevo, avanza `dt` segundos y devuelve lo que cambió: qué, y si quedó arreglado.
    fn work(&mut self, armor: &Armor, condition: &mut Condition, still: bool, dt: f32) -> Vec<(Fault, bool)> {
        let mut news = Vec::new();
        for (part, &health) in condition.health.iter().enumerate() {
            let known = self.jobs.iter().any(|job| job.part == part) || self.covered.contains(&part);
            if health > 0.0 || known {
                continue;
            }
            if let Some(fault) = fault_of(armor, part) {
                let total = fault.takes(armor.components[part].exposed);
                self.jobs.push(Job { fault, part, left: total, total, held: false });
                news.push((fault, false));
            }
        }
        let crew = || armor.components.iter().zip(&condition.health).filter(|(part, _)| part.kind == Kind::Crew);
        let (well, all) = (crew().filter(|&(_, &health)| health > 0.0).count(), crew().count());
        // De uno solo a todos.
        let share = well.saturating_sub(1) as f32 / all.saturating_sub(1).max(1) as f32;
        let pace = ALONE.lerp(1.0, share);
        for job in &mut self.jobs {
            job.held = job.fault.outside() && !still;
            if !job.held {
                job.left -= dt * pace;
            }
        }
        for job in self.jobs.extract_if(.., |job| job.left <= 0.0) {
            if job.fault.wound() {
                self.covered.push(job.part);
            } else {
                condition.health[job.part] = PATCHED;
            }
            news.push((job.fault, true));
        }
        news
    }
}

/// Lo que rinde un tanque. Sin `Repairs` nadie reemplaza a los heridos, salvo al cargador.
fn assess(armor: &Armor, condition: &Condition, repairs: Option<&Repairs>) -> Fitness {
    let mut fitness = Fitness::default();
    for (i, (part, &health)) in armor.components.iter().zip(&condition.health).enumerate() {
        let (whole, health) = (health > 0.0, health as f32);
        // Con la pieza rota, nada; apenas viva, `least`; sana, todo.
        let share = |least: f32| if whole { least + (1.0 - least) * health } else { 0.0 };
        let Some(fault) = fault_of(armor, i) else {
            // Con la rejilla destrozada el motor anda, pero levanta temperatura y hay que cuidarlo.
            if part.kind == Kind::Engine {
                fitness.power *= 0.75 + 0.25 * health;
            }
            continue;
        };
        let covered = repairs.map_or(fault == Fault::Loader, |repairs| repairs.covered.contains(&i));
        // Un herido no trabaja peor de a poco: está o no está.
        let hand = match (whole, covered) {
            (true, _) => 1.0,
            (false, true) => STAND_IN,
            (false, false) => 0.0,
        };
        match fault {
            Fault::Track(side) => fitness.tracks[(side == Side::Right) as usize] = whole,
            Fault::Engine => {
                fitness.engine = whole;
                fitness.power *= share(0.4);
            }
            Fault::Transmission => fitness.power *= share(0.5),
            Fault::Gun => {
                fitness.cannon &= whole;
                fitness.spread *= 1.0 + 2.0 * (1.0 - health);
            }
            Fault::Turret => fitness.traverse *= share(0.3),
            Fault::Sight => fitness.sight &= whole,
            Fault::Driver => {
                fitness.driving = hand;
                if hand == 0.0 {
                    fitness.power = 0.0;
                }
            }
            Fault::Gunner => {
                fitness.traverse *= hand;
                fitness.elevation = hand;
                fitness.coaxial = hand > 0.0;
                fitness.cannon &= hand > 0.0;
            }
            Fault::Loader => fitness.loading = hand,
        }
    }
    fitness
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn tend(
    time: Res<Time>,
    mut news: MessageWriter<FaultNews>,
    mut tanks: Query<(Entity, &mut Damage, &mut Fitness, &VehicleState, Option<&mut Repairs>), Without<Dying>>,
) {
    for (tank, mut damage, mut fitness, state, mut repairs) in &mut tanks {
        if damage.condition.fate.is_some() {
            continue;
        }
        if let Some(repairs) = &mut repairs {
            let still = state.motion.speed.abs() < STILL.0 && state.motion.yaw_rate.abs() < STILL.1;
            let Damage { armor, condition } = &mut *damage;
            for (fault, fixed) in repairs.work(armor, condition, still, time.delta_secs()) {
                news.write(FaultNews { tank, fault, fixed });
            }
        }
        fitness.set_if_neq(assess(&damage.armor, &damage.condition, repairs.as_deref()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(armor: &Armor, name: &str) -> usize {
        armor.components.iter().position(|part| part.name == name).unwrap_or_else(|| panic!("falta {name}"))
    }

    fn all() -> [Armor; 4] {
        [Armor::panzer_ii(), Armor::tiger(), Armor::sherman(), Armor::m1a2()]
    }

    /// En los cuatro tanques se puede romper lo mismo.
    #[test]
    fn every_tank_can_lose_each_thing() {
        use Fault::*;
        let faults = [Track(Side::Left), Track(Side::Right), Engine, Transmission, Gun, Turret, Sight, Driver, Gunner, Loader];
        for armor in all() {
            let found: Vec<Fault> = (0..armor.components.len()).filter_map(|i| fault_of(&armor, i)).collect();
            for fault in faults {
                assert!(found.contains(&fault), "a uno le falta {fault:?}");
            }
            assert_eq!(assess(&armor, &Condition::new(&armor), None), Fitness::default());
        }
    }

    /// Todo lo que se rompe se arregla, a medias, y ahí queda andando peor que antes.
    #[test]
    fn the_crew_patches_up_everything() {
        for armor in all() {
            let (mut condition, mut repairs) = (Condition::new(&armor), Repairs::default());
            for i in 0..armor.components.len() {
                if armor.components[i].kind != Kind::Crew {
                    condition.health[i] = 0.0;
                }
            }
            let broken = repairs.work(&armor, &mut condition, true, 0.0);
            assert!(broken.len() >= 7 && broken.iter().all(|&(_, fixed)| !fixed));
            let fitness = assess(&armor, &condition, Some(&repairs));
            assert_eq!((fitness.tracks, fitness.power, fitness.traverse), ([false; 2], 0.0, 0.0));
            assert!(!fitness.cannon && !fitness.sight && !fitness.engine && fitness.coaxial);

            let fixed: usize = (0..60).map(|_| repairs.work(&armor, &mut condition, true, 0.5).len()).sum();
            assert_eq!(fixed, broken.len());
            assert!(repairs.jobs.is_empty());
            let fitness = assess(&armor, &condition, Some(&repairs));
            assert_eq!(fitness.tracks, [true; 2]);
            assert!(fitness.cannon && fitness.sight && fitness.engine);
            assert!((0.2..0.8).contains(&fitness.power) && (0.4..0.9).contains(&fitness.traverse) && fitness.spread > 1.5);
            // Lo que ya se arregló no se vuelve a contar.
            assert!(repairs.work(&armor, &mut condition, true, 1.0).is_empty());
        }
    }

    /// Para arreglar una oruga hay que quedarse quieto; lo de adentro sigue igual.
    #[test]
    fn a_track_waits_until_the_tank_stops() {
        let armor = Armor::tiger();
        let (mut condition, mut repairs) = (Condition::new(&armor), Repairs::default());
        condition.health[part(&armor, "oruga izquierda")] = 0.0;
        condition.health[part(&armor, "mira del artillero")] = 0.0;
        for _ in 0..80 {
            repairs.work(&armor, &mut condition, false, 0.5);
        }
        assert_eq!(repairs.jobs.len(), 1);
        assert!(repairs.jobs[0].held && repairs.jobs[0].progress() == 0.0);
        repairs.work(&armor, &mut condition, true, 26.0);
        assert!(repairs.jobs.is_empty());
    }

    /// Un herido deja su puesto vacío unos segundos; después lo ocupa otro, más lento. No se cura.
    #[test]
    fn someone_takes_the_place_of_the_wounded() {
        for armor in all() {
            let (mut condition, mut repairs) = (Condition::new(&armor), Repairs::default());
            let driver = part(&armor, "conductor");
            condition.health[driver] = 0.0;
            assert_eq!(repairs.work(&armor, &mut condition, true, 0.1), [(Fault::Driver, false)]);
            assert_eq!(assess(&armor, &condition, Some(&repairs)).power, 0.0);
            assert_eq!(repairs.work(&armor, &mut condition, true, 15.0), [(Fault::Driver, true)]);
            let fitness = assess(&armor, &condition, Some(&repairs));
            assert_eq!((fitness.power, fitness.driving, condition.health[driver]), (1.0, STAND_IN, 0.0));
            // A un enemigo no lo reemplaza nadie, pero siempre hay quien cargue.
            assert_eq!(assess(&armor, &condition, None).power, 0.0);
            condition.health.fill(1.0);
            let loader = (0..armor.components.len()).find(|&i| fault_of(&armor, i) == Some(Fault::Loader)).unwrap();
            condition.health[loader] = 0.0;
            assert_eq!(assess(&armor, &condition, None).loading, STAND_IN);
        }
    }

    /// Con menos gente se tarda más.
    #[test]
    fn a_short_crew_works_slower() {
        let armor = Armor::sherman();
        let time = |wounded: &[&str]| {
            let (mut condition, mut repairs) = (Condition::new(&armor), Repairs::default());
            condition.health[part(&armor, "motor")] = 0.0;
            wounded.iter().for_each(|name| condition.health[part(&armor, name)] = 0.0);
            (1..).find(|_| repairs.work(&armor, &mut condition, true, 0.1).contains(&(Fault::Engine, true))).unwrap()
        };
        let (full, few) = (time(&[]), time(&["ayudante", "cargador", "comandante"]));
        assert!(few as f32 > 1.3 * full as f32, "{full} y {few}");
    }
}
