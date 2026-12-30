//! Un arma con sus cargadores: cadencia, cambio de cargador y munición restante.

use armor::Penetrator;
use ballistics::{Environment, FiringTable, Weapon};

pub struct Gun {
    pub weapon: Weapon,
    tables: Vec<FiringTable>,
    penetrators: Vec<Penetrator>,
    /// Tiros de cada cargador guardado, por munición.
    stock: Vec<Vec<u32>>,
    /// Tiros del cargador puesto. `None` mientras se cambia o si no queda nada.
    loaded: Option<u32>,
    selected: usize,
    cooldown: f64,
    reload: Option<f64>,
    fired: u32,
    /// Rapidez de los que cargan: 1 con todos sanos.
    pub pace: f64,
}

/// Un tiro que acaba de salir.
#[derive(Debug, PartialEq)]
pub struct Discharge {
    pub round: usize,
    pub tracer: bool,
}

impl Gun {
    pub fn new(weapon: Weapon, environment: &Environment) -> Self {
        let tables = weapon.rounds.iter().map(|round| FiringTable::new(round, environment, weapon.table_range)).collect();
        let penetrators = weapon.rounds.iter().map(Penetrator::new).collect();
        let mut stock: Vec<Vec<u32>> =
            weapon.rounds.iter().map(|round| vec![weapon.magazine; round.magazines as usize]).collect();
        // Empieza cargado con la primera munición que haya.
        let selected = stock.iter().position(|magazines| !magazines.is_empty()).unwrap_or(0);
        let loaded = stock.get_mut(selected).and_then(Vec::pop);
        Self { weapon, tables, penetrators, stock, loaded, selected, cooldown: 0.0, reload: None, fired: 0, pace: 1.0 }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn penetrator(&self, round: usize) -> Penetrator {
        self.penetrators[round]
    }

    pub fn table(&self) -> &FiringTable {
        &self.tables[self.selected]
    }

    /// Milímetros que perfora de frente una munición a una distancia; 0 si no llega.
    pub fn capacity(&self, round: usize, range: f64) -> f64 {
        self.tables[round].at(range).map_or(0.0, |solution| self.penetrators[round].capacity(solution.speed))
    }

    /// Tiros en el cargador puesto.
    pub fn loaded(&self) -> u32 {
        self.loaded.unwrap_or(0)
    }

    /// Tiros guardados de una munición, sin contar el cargador puesto.
    pub fn stored(&self, round: usize) -> u32 {
        self.stock[round].iter().sum()
    }

    /// Avance del cambio de cargador, de 0 a 1.
    pub fn progress(&self) -> Option<f64> {
        self.reload.map(|left| (1.0 - left / self.weapon.reload).clamp(0.0, 1.0))
    }

    /// Cambia de munición, o sea, de cargador. El empezado se guarda.
    pub fn select(&mut self, round: usize) {
        if round != self.selected && round < self.stock.len() && self.stored(round) > 0 {
            self.stow();
            self.selected = round;
            self.reload = Some(self.weapon.reload);
        }
    }

    /// Cambia el cargador empezado por uno más lleno, si hay.
    pub fn reload(&mut self) {
        let best = self.stock[self.selected].iter().max().copied().unwrap_or(0);
        if self.reload.is_none() && best > self.loaded() {
            self.stow();
            self.reload = Some(self.weapon.reload);
        }
    }

    fn stow(&mut self) {
        if let Some(left) = self.loaded.take() {
            self.stock[self.selected].push(left);
        }
    }

    /// Avanza `dt` segundos y dispara si corresponde.
    pub fn update(&mut self, dt: f64, trigger: bool) -> Option<Discharge> {
        // El resto de un paso se descuenta del tiro siguiente, así la cadencia media es exacta.
        self.cooldown = (self.cooldown - dt).max(-dt);
        if let Some(left) = &mut self.reload {
            *left -= dt * self.pace;
            if *left > 0.0 {
                return None;
            }
            self.reload = None;
            let magazines = &mut self.stock[self.selected];
            magazines.sort_unstable();
            self.loaded = magazines.pop();
        }
        if !trigger || self.cooldown > 0.0 {
            return None;
        }
        let left = self.loaded.as_mut()?;
        *left -= 1;
        self.cooldown += 60.0 / self.weapon.fire_rate;
        let tracer = self.fired.is_multiple_of(self.weapon.tracer_every);
        self.fired += 1;
        if *left == 0 {
            self.loaded = None;
            if self.stored(self.selected) > 0 {
                self.reload = Some(self.weapon.reload);
            }
        }
        Some(Discharge { round: self.selected, tracer })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 120.0;

    fn cannon() -> Gun {
        Gun::new(Weapon::kwk_30(), &Environment::default())
    }

    /// Mantiene el gatillo apretado y devuelve cuántos tiros salieron.
    fn hold(gun: &mut Gun, seconds: f64) -> usize {
        (0..(seconds / DT).round() as usize).filter(|_| gun.update(DT, true).is_some()).count()
    }

    #[test]
    fn a_magazine_empties_at_the_real_rate_and_reloads_alone() {
        let mut gun = cannon();
        // Diez tiros a 280 por minuto: el último sale a los 1,93 s.
        assert_eq!(hold(&mut gun, 1.90), 9);
        assert_eq!(hold(&mut gun, 0.10), 1);
        assert!(gun.progress().is_some());
        let change = gun.weapon.reload;
        assert_eq!(hold(&mut gun, change - 0.1), 0);
        assert_eq!(hold(&mut gun, 0.2), 1);
        assert_eq!((gun.loaded(), gun.stored(0)), (9, 70));
    }

    #[test]
    fn changing_ammunition_takes_time_and_keeps_the_started_magazine() {
        let mut gun = cannon();
        hold(&mut gun, 0.5);
        assert_eq!(gun.loaded(), 7);
        gun.select(1);
        assert_eq!((gun.loaded(), gun.stored(0)), (0, 87));
        assert_eq!(hold(&mut gun, 1.0), 0);
        assert_eq!(hold(&mut gun, 2.6), 1);
        assert_eq!(gun.selected(), 1);
        assert!(gun.loaded() > 0);
        gun.select(0);
        assert_eq!(gun.stored(1), 29);
    }

    #[test]
    fn it_fires_exactly_what_it_carries() {
        let mut gun = cannon();
        assert_eq!(hold(&mut gun, 120.0), 90);
        assert_eq!((gun.loaded(), gun.stored(0), gun.progress()), (0, 0, None));
        gun.select(2);
        assert_eq!(hold(&mut gun, 90.0), 60);
        let mut machine_gun = Gun::new(Weapon::mg_34(), &Environment::default());
        assert_eq!(hold(&mut machine_gun, 600.0), 2250);
    }

    #[test]
    fn it_starts_with_whatever_there_is() {
        let mut weapon = Weapon::kwk_30();
        weapon.rounds[0].magazines = 0;
        let gun = Gun::new(weapon, &Environment::default());
        assert_eq!((gun.selected(), gun.loaded(), gun.stored(0), gun.stored(1)), (1, 10, 0, 20));
        let mut weapon = Weapon::kwk_30();
        weapon.rounds.iter_mut().for_each(|round| round.magazines = 0);
        let mut gun = Gun::new(weapon, &Environment::default());
        assert_eq!((gun.loaded(), hold(&mut gun, 5.0)), (0, 0));
    }

    #[test]
    fn manual_reload_only_when_it_helps() {
        let mut gun = cannon();
        gun.reload();
        assert_eq!(gun.progress(), None);
        gun.update(DT, true);
        gun.reload();
        assert!(gun.progress().is_some());
        assert_eq!(gun.stored(0), 89);
    }
}
