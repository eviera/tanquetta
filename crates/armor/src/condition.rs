use glam::{DQuat, DVec3};

use crate::{Armor, Component, Kind, Mount, Report, Turret, Verdict};

/// Energía de un impacto típico de 2 cm, en joules: la escala de `Wear`.
const TYPICAL: f64 = 30_000.0;
/// Integridad por segundo que se come un incendio.
const FIRE: f64 = 5.0;
/// Segundos que tarda en arder la munición que está detrás de paneles. ESTIMADO.
const VENTING: f64 = 9.0;

/// Choques, todo ESTIMADO. Joules por kilo de tanque: hasta el primero no pasa nada, y de ahí al segundo se destroza lo que tocó. Contra
/// una roca son unos 9 y unos 27 km/h.
pub const HARMLESS: f64 = 3.0;
const WRECKING: f64 = 28.0;
/// Metros en los que el golpe se siente adentro del tanque, y puntos de integridad que cuesta uno que destroza.
const JOLT: f64 = 0.5;
const DENT: f64 = 6.0;

/// Cuánto sufre una pieza un golpe que le da de lleno.
fn frailty(part: &Component) -> f64 {
    match part.kind {
        Kind::Track(_) => 1.1,
        Kind::Gun if part.exposed => 1.1,
        Kind::Gun => 0.15,
        Kind::Optics => 0.8,
        Kind::Transmission => 0.6,
        Kind::Engine => 0.4,
        Kind::TurretRing | Kind::Radio => 0.5,
        Kind::Fuel => 0.3,
        Kind::Crew => 0.35,
        // Los estantes aguantan.
        Kind::Ammo => 0.0,
    }
}

/// Nombre del artillero en los datos.
const GUNNER: &str = "artillero";

/// Cómo termina un tanque.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// La munición detona de golpe.
    Explosion,
    /// La munición arde: chorros de fuego por las escotillas, y a veces termina explotando.
    CookOff,
    /// Se incendia el motor y arde entero.
    Burn,
    /// Sin tripulación: queda quieto y humeando.
    KnockedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Se inutilizó una pieza.
    Broken(usize),
    Fire,
    Extinguished,
    /// Arde la munición, pero el fuego sale por los paneles y no llega a la tripulación.
    Venting,
    Doomed(Fate),
}

/// Estado de un tanque en combate.
#[derive(Clone, Debug)]
pub struct Condition {
    /// De 1 (sana) a 0 (inutilizada), en el orden de `Armor::components`.
    pub health: Vec<f64>,
    /// De 100 a 0.
    pub integrity: f64,
    /// Segundos hasta que el extintor apaga el incendio, si puede.
    fire: Option<f64>,
    /// Lleva munición adentro que puede arder o explotar.
    loaded: bool,
    /// Lleva munición detrás de paneles, que solo puede arder.
    sealed: bool,
    /// Segundos que le quedan ardiendo.
    venting: Option<f64>,
    pub fate: Option<Fate>,
}

impl Condition {
    pub fn new(armor: &Armor) -> Self {
        let ammunition = |vented| armor.components.iter().any(|part| part.kind == Kind::Ammo && part.vented == vented);
        Self {
            health: vec![1.0; armor.components.len()],
            integrity: 100.0,
            fire: None,
            loaded: ammunition(false),
            sealed: ammunition(true),
            venting: None,
            fate: None,
        }
    }

    /// Un tanque que ya viene golpeado: `damage` va de 0 a 1. Todo está gastado, pero nada deja de funcionar. ESTIMADO.
    pub fn worn(armor: &Armor, damage: f64) -> Self {
        let mut condition = Self::new(armor);
        condition.integrity *= 1.0 - damage;
        condition.health.fill(1.0 - 0.7 * damage);
        condition
    }

    pub fn on_fire(&self) -> bool {
        self.fire.is_some()
    }

    /// Fuerza con la que sale el fuego por los paneles, de 0 a 1.
    pub fn venting(&self) -> f64 {
        self.venting.map_or(0.0, |left| (left / 3.0).min(1.0) * ((VENTING - left) / 0.4).clamp(0.05, 1.0))
    }

    /// Aplica un impacto y cuenta qué cambió.
    pub fn take(&mut self, armor: &Armor, report: &Report, roll: &mut dyn FnMut() -> f64) -> Vec<Event> {
        let mut events = Vec::new();
        if self.fate.is_some() {
            return events;
        }
        let wear = match report.verdict {
            Verdict::Ricochet => armor.wear.ricochet,
            Verdict::Stopped => armor.wear.stopped,
            Verdict::Partial => armor.wear.partial,
            // Atravesar una oruga no es atravesar el tanque.
            Verdict::Penetrated if report.running_gear => armor.wear.stopped,
            Verdict::Penetrated => armor.wear.penetrated,
            Verdict::Burst => armor.wear.burst,
        };
        // Una bala de fusil raya la pintura; no gasta un tanque en proporción a su energía. De los calibres grandes tampoco se cuenta
        // toda: la mayor parte se va en agujerear la chapa. ESTIMADO.
        let force = report.energy / TYPICAL;
        self.integrity -= wear * force.powf(1.6).min(3.0) * (force / 4.0).max(1.0).sqrt();
        let mut ending = None;
        for &(i, energy) in &report.damage {
            let component = &armor.components[i];
            let before = self.health[i];
            let after = (before - energy / 1000.0 / component.toughness).max(0.0);
            let lost = before - after;
            self.health[i] = after;
            self.integrity -= component.weight * lost;
            if before > 0.0 && after == 0.0 {
                events.push(Event::Broken(i));
            }
            // Las probabilidades son ESTIMADAS. Los primeros Sherman ardían en la mayoría de las perforaciones serias.
            match component.kind {
                Kind::Ammo if component.vented => {
                    if self.sealed && lost > 0.02 && roll() < 0.06 + 0.94 * lost {
                        (self.sealed, self.venting) = (false, Some(VENTING));
                        events.push(Event::Venting);
                    }
                }
                Kind::Ammo if lost > 0.02 && roll() < 0.06 + 0.28 * lost => {
                    ending = Some(if roll() < 0.3 { Fate::Explosion } else { Fate::CookOff });
                }
                Kind::Fuel if lost > 0.05 && roll() < 0.05 + 0.35 * lost => self.ignite(&mut events, roll),
                Kind::Engine if lost > 0.05 && roll() < 0.45 * lost => self.ignite(&mut events, roll),
                _ => {}
            }
        }
        let mut crew = armor.components.iter().zip(&self.health).filter(|(component, _)| component.kind == Kind::Crew).peekable();
        if ending.is_none() && crew.peek().is_some() && crew.all(|(_, &health)| health == 0.0) {
            ending = Some(Fate::KnockedOut);
        }
        if ending.is_none() && self.integrity <= 0.0 {
            ending = Some(match roll() {
                chance if self.sealed && chance < 0.6 => Fate::CookOff,
                _ if !self.loaded => Fate::Burn,
                chance if chance < 0.25 => Fate::Explosion,
                chance if chance < 0.75 => Fate::CookOff,
                _ => Fate::Burn,
            });
        }
        if let Some(fate) = ending {
            events.push(self.doom(fate));
        }
        events
    }

    /// Un choque de `severity` joules por kilo, que tocó al tanque en `points`, en sus ejes. Lastima lo que está cerca, y si es muy
    /// fuerte sacude a toda la tripulación. No prende fuego: si agota el tanque, queda tirado.
    pub fn crash(
        &mut self,
        armor: &Armor,
        turret: &Turret,
        points: &[DVec3],
        severity: f64,
        roll: &mut dyn FnMut() -> f64,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        let force = (severity - HARMLESS) / (WRECKING - HARMLESS);
        if self.fate.is_some() || force <= 0.0 {
            return events;
        }
        let spin = DQuat::from_rotation_y(-turret.yaw);
        for (i, part) in armor.components.iter().enumerate() {
            let own = |point: &DVec3| if part.mount == Mount::Turret { spin * (*point - turret.pivot) } else { *point };
            let away = points.iter().map(|point| part.distance(own(point))).fold(f64::INFINITY, f64::min);
            let shaken = if part.kind == Kind::Crew { 0.12 * (force - 1.0).max(0.0) } else { 0.0 };
            let hurt = (force * (-away / JOLT).exp() * frailty(part) + shaken) * (0.85 + 0.3 * roll());
            let before = self.health[i];
            // Lo que apenas se movió no cuenta.
            let after = if hurt < 0.03 { before } else { (before - hurt).max(0.0) };
            self.health[i] = after;
            self.integrity -= part.weight * (before - after);
            if before > 0.0 && after == 0.0 {
                events.push(Event::Broken(i));
            }
        }
        self.integrity -= DENT * force;
        let mut crew = armor.components.iter().zip(&self.health).filter(|(part, _)| part.kind == Kind::Crew);
        if self.integrity <= 0.0 || crew.all(|(_, &health)| health == 0.0) {
            events.push(self.doom(Fate::KnockedOut));
        }
        events
    }

    fn ignite(&mut self, events: &mut Vec<Event>, roll: &mut dyn FnMut() -> f64) {
        if self.fire.is_none() {
            // Uno de cada tres incendios lo apagan los extintores fijos.
            self.fire = Some(if roll() < 0.35 { 3.0 + 4.0 * roll() } else { f64::INFINITY });
            events.push(Event::Fire);
        }
    }

    /// Pasa el tiempo: el fuego avanza o se apaga.
    pub fn burn(&mut self, dt: f64, roll: &mut dyn FnMut() -> f64) -> Option<Event> {
        self.venting = self.venting.map(|left| left - dt).filter(|&left| left > 0.0);
        let left = self.fire.as_mut().filter(|_| self.fate.is_none())?;
        *left -= dt;
        if *left <= 0.0 {
            self.fire = None;
            return Some(Event::Extinguished);
        }
        self.integrity -= FIRE * dt;
        // Cuando el fuego llega a la munición, el tanque se cocina por dentro.
        (self.integrity <= 0.0)
            .then(|| self.doom(if roll() < 0.55 && (self.loaded || self.sealed) { Fate::CookOff } else { Fate::Burn }))
    }

    /// Si puede moverse: le hacen falta el motor, la transmisión, las dos orugas y el conductor.
    pub fn can_drive(&self, armor: &Armor) -> bool {
        self.fate.is_none()
            && armor.components.iter().zip(&self.health).all(|(component, &health)| {
                let vital = match component.kind {
                    // La rejilla va afuera: rota, el motor sigue andando.
                    Kind::Engine => !component.exposed,
                    Kind::Transmission | Kind::Track(_) => true,
                    Kind::Crew => component.name == "conductor",
                    _ => false,
                };
                !vital || health > 0.0
            })
    }

    /// Si puede apuntar y tirar: le hacen falta el cañón, el anillo de la torreta y quien apunta, que en los tanques chicos es el
    /// comandante.
    pub fn can_shoot(&self, armor: &Armor) -> bool {
        let has_gunner = armor.components.iter().any(|component| component.name == GUNNER);
        let aims = if has_gunner { GUNNER } else { "comandante" };
        self.fate.is_none()
            && armor.components.iter().zip(&self.health).all(|(component, &health)| {
                let vital = match component.kind {
                    Kind::Gun | Kind::TurretRing => true,
                    Kind::Crew => component.name == aims,
                    _ => false,
                };
                !vital || health > 0.0
            })
    }

    /// Si un tripulante sigue en condiciones de hacer lo suyo. El que no figura en los datos, sí.
    pub fn crewman_well(&self, armor: &Armor, name: &str) -> bool {
        armor
            .components
            .iter()
            .zip(&self.health)
            .all(|(part, &health)| part.kind != Kind::Crew || part.name != name || health > 0.0)
    }

    /// Le rompieron alguna mira de la torreta: ve y apunta peor.
    pub fn half_blind(&self, armor: &Armor) -> bool {
        let mut parts = armor.components.iter().zip(&self.health);
        parts.any(|(part, &health)| part.kind == Kind::Optics && part.mount == Mount::Turret && health == 0.0)
    }

    /// Condena al tanque.
    pub fn doom(&mut self, fate: Fate) -> Event {
        self.integrity = 0.0;
        self.fate = Some(fate);
        Event::Doomed(fate)
    }
}
