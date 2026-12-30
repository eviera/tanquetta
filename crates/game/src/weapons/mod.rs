//! Armas del tanque: puntería, disparo, vuelo de los proyectiles e impactos.

pub mod effects;
pub mod gun;
pub mod projectile;
#[cfg(test)]
mod tests;

use avian3d::prelude::*;
use ballistics::{Environment, Shot, Weapon, scatter};
use bevy::prelude::*;
use map::{Crew, Model, Unit};

use crate::{
    damage::Dying,
    vehicle::{
        Fitness, Tank, Turret,
        spec::TankSpec,
        turret::{aim_turrets, gun_pose},
    },
};
use gun::Gun;
pub use projectile::{Impact, Projectile, Surface};

/// Distancia a la que se cruzan la ametralladora y el cañón, en metros. ESTIMADO: así el desvío respecto de la mira no pasa
/// de 60 cm en toda la escala.
const CONVERGENCE: f32 = 800.0;
/// Cuánto se espera después de recorrer las opciones antes de tocar el cargador, en segundos.
const SETTLE: f64 = 0.8;

pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Weather>()
            .init_resource::<Dice>()
            .add_message::<Fired>()
            .add_message::<Impact>()
            .add_systems(FixedUpdate, (operate_guns.in_set(Shooting), projectile::fly).chain())
            .add_systems(FixedPostUpdate, lay_guns.after(PhysicsSystems::Last).before(aim_turrets));
    }
}

/// Cuando salen los tiros. Los artilleros enemigos deciden antes.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shooting;

/// Aire y viento del mapa.
#[derive(Resource, Default)]
pub struct Weather(pub Environment);

/// Azar. Con semilla fija en pruebas y capturas, para que se repitan; en el juego cambia en cada partida.
#[derive(Resource)]
pub struct Dice(pub u64);

impl Default for Dice {
    fn default() -> Self {
        Self(0x1943)
    }
}

impl Dice {
    /// Entre 0 y 1 (SplitMix64).
    pub fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll() as f32
    }

    /// Dos valores de una distribución normal estándar.
    pub fn normal(&mut self) -> [f64; 2] {
        let radius = (-2.0 * (1.0 - self.roll()).ln()).sqrt();
        let (sin, cos) = (std::f64::consts::TAU * self.roll()).sin_cos();
        [radius * cos, radius * sin]
    }

    /// Vector al azar dentro de una esfera de radio 1.
    pub fn ball(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.range(-1.0, 1.0), self.range(-1.0, 1.0), self.range(-1.0, 1.0));
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }
}

/// Las armas de un tanque.
#[derive(Component)]
#[require(Trigger)]
pub struct Armament {
    pub cannon: Gun,
    pub coaxial: Gun,
    /// Lo elegido en pantalla: las municiones del cañón y, al final, la ametralladora.
    slot: usize,
    /// Segundos hasta cambiar de verdad el cargador, para poder pasar de largo por las opciones.
    settle: f64,
    /// Distancia puesta en la mira. Sin mira, el artillero usa la del blanco.
    pub sight: Option<f64>,
}

impl Armament {
    #[cfg(test)]
    pub fn usual(model: Model) -> Self {
        let [cannon, coaxial] = Self::weapons(model);
        Self::carrying(cannon, coaxial)
    }

    /// El cañón y la ametralladora coaxial de cada tanque.
    pub fn weapons(model: Model) -> [Weapon; 2] {
        match model {
            Model::PanzerII => [Weapon::kwk_30(), Weapon::mg_34()],
            Model::Tiger => {
                // La misma ametralladora que el Panzer II, con el doble de cartuchos.
                let mut coaxial = Weapon::mg_34();
                coaxial.rounds[0].magazines *= 2;
                [Weapon::kwk_36(), coaxial]
            }
            Model::Sherman => [Weapon::m3_75mm(), Weapon::m1919a4()],
            Model::Abrams => [Weapon::m256_120mm(), Weapon::m240()],
        }
    }

    /// Las de un enemigo: cuánto tarda en recargar depende de su tripulación.
    pub fn manned(unit: &Unit, crew: &Crew) -> Self {
        let mut armament = Self::of(unit);
        for gun in [&mut armament.cannon, &mut armament.coaxial] {
            gun.weapon.reload *= crew.loading as f64;
        }
        armament
    }

    /// Con los tiros que lleva ese tanque en el mapa.
    pub fn of(unit: &Unit) -> Self {
        let [cannon, coaxial] = Self::weapons(unit.model).map(|mut weapon| {
            for round in &mut weapon.rounds {
                round.magazines = unit.rounds(&round.name) / weapon.magazine;
            }
            weapon
        });
        Self::carrying(cannon, coaxial)
    }

    fn carrying(cannon: Weapon, coaxial: Weapon) -> Self {
        let environment = Environment::default();
        let (cannon, coaxial) = (Gun::new(cannon, &environment), Gun::new(coaxial, &environment));
        Self { slot: cannon.selected(), cannon, coaxial, settle: 0.0, sight: None }
    }

    pub fn slot(&self) -> usize {
        self.slot
    }

    /// Cuántas opciones hay para elegir.
    pub fn slots(&self) -> usize {
        self.cannon.weapon.rounds.len() + 1
    }

    /// Si lo elegido es la ametralladora.
    pub fn on_coaxial(&self) -> bool {
        self.slot + 1 == self.slots()
    }

    /// El arma elegida, con la que se apunta.
    pub fn active(&self) -> &Gun {
        if self.on_coaxial() { &self.coaxial } else { &self.cannon }
    }

    /// Tiros que quedan de una opción, contando el cargador puesto.
    pub fn remaining(&self, slot: usize) -> u32 {
        if slot + 1 >= self.slots() {
            return self.coaxial.loaded() + self.coaxial.stored(0);
        }
        self.cannon.stored(slot) + if slot == self.cannon.selected() { self.cannon.loaded() } else { 0 }
    }

    fn choose(&mut self, slot: usize, settle: f64) {
        // La última tecla es siempre la ametralladora, aunque el cañón lleve menos municiones.
        let slot = slot.min(self.slots() - 1);
        if self.remaining(slot) > 0 {
            (self.slot, self.settle) = (slot, settle);
        }
    }

    /// Pasa a la opción siguiente o anterior que tenga munición.
    fn cycle(&mut self, step: i32) {
        let count = self.slots() as i32;
        let mut next = (1..count).map(|i| (self.slot as i32 + step * i).rem_euclid(count) as usize);
        if let Some(slot) = next.find(|&slot| self.remaining(slot) > 0) {
            self.choose(slot, SETTLE);
        }
    }

    /// Cambia el cargador si hace falta, cuando el jugador se decidió o aprieta el gatillo.
    fn commit(&mut self, dt: f64, trigger: bool) {
        self.settle -= dt;
        if !self.on_coaxial() && (self.settle <= 0.0 || trigger) {
            self.cannon.select(self.slot);
        }
    }
}

/// Lo que pide el artillero.
#[derive(Component, Default)]
pub struct Trigger {
    /// Dispara lo que está elegido.
    pub main: bool,
    /// Dispara siempre la ametralladora.
    pub coaxial: bool,
    pub select: Option<usize>,
    pub cycle: i32,
    pub reload: bool,
}

/// Salió un tiro.
#[derive(Message)]
pub struct Fired {
    pub shooter: Entity,
    pub muzzle: Vec3,
    pub direction: Vec3,
    /// El del cañón, aunque el proyectil sea más angosto.
    pub caliber: f32,
    /// Nombre de la munición.
    pub round: String,
    pub carrier: Vec3,
}

/// Boca y dirección de cada arma para un tanque ubicado en `tank`: cañón y ametralladora.
pub fn muzzles(spec: &TankSpec, turret: &Turret, tank: Transform) -> [(Vec3, Vec3); 2] {
    let (x, length, _) = spec.turret.barrel;
    let gun = gun_pose(&spec.turret, turret, tank);
    let cannon = gun.transform_point(Vec3::new(x, 0.0, -length));
    let ahead = *gun.forward();
    let coaxial = gun.transform_point(spec.turret.coaxial.unwrap_or((x, 0.0, -length)).into());
    [(cannon, ahead), (coaxial, (cannon + ahead * CONVERGENCE - coaxial).normalize())]
}

/// Calcula cuánto levantar el cañón según la distancia al blanco y la tabla de tiro de la munición elegida.
fn lay_guns(mut tanks: Query<(&Armament, &Position, &mut Turret)>) {
    for (armament, position, mut turret) in &mut tanks {
        let Some(target) = turret.target else { continue };
        let table = armament.active().table();
        let range = armament.sight.unwrap_or(target.distance(position.0) as f64).min(table.max_range());
        turret.superelevation = table.at(range).map_or(0.0, |solution| solution.elevation as f32);
    }
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn operate_guns(
    mut commands: Commands,
    time: Res<Time>,
    mut dice: ResMut<Dice>,
    mut fired: MessageWriter<Fired>,
    mut tanks: Query<(Entity, &Tank, &Fitness, &Turret, &mut Armament, &mut Trigger, Forces), Without<Dying>>,
) {
    for (owner, Tank(spec), fitness, turret, mut armament, mut trigger, mut forces) in &mut tanks {
        if let Some(slot) = trigger.select.take() {
            armament.choose(slot, 0.0);
        }
        match std::mem::take(&mut trigger.cycle) {
            0 => {}
            step => armament.cycle(step),
        }
        if std::mem::take(&mut trigger.reload) {
            armament.cannon.reload();
            armament.coaxial.reload();
        }
        armament.commit(time.delta_secs_f64(), trigger.main);
        let on_coaxial = armament.on_coaxial();
        let place = Transform::from_translation(forces.position()).with_rotation(forces.rotation());
        let muzzles = muzzles(spec, turret, place);
        let armament = &mut *armament;
        let guns = [
            (&mut armament.cannon, trigger.main && !on_coaxial && fitness.cannon, fitness.spread),
            (&mut armament.coaxial, (trigger.coaxial || (trigger.main && on_coaxial)) && fitness.coaxial, 1.0),
        ];
        for ((gun, pulled, spread), (muzzle, axis)) in guns.into_iter().zip(muzzles) {
            gun.pace = fitness.loading as f64;
            let Some(discharge) = gun.update(time.delta_secs_f64(), pulled) else { continue };
            let round = &gun.weapon.rounds[discharge.round];
            let carrier = forces.velocity_at_point(muzzle);
            let direction = scatter(axis.as_dvec3(), gun.weapon.dispersion * spread as f64, dice.normal());
            let shot = Shot::fire(round, muzzle.as_dvec3(), direction, carrier.as_dvec3());
            // El retroceso: el mismo impulso que se lleva el proyectil, al revés.
            forces.apply_linear_impulse_at_point(-axis * (round.mass * round.muzzle_velocity) as f32, muzzle);
            fired.write(Fired {
                shooter: owner,
                muzzle,
                direction: direction.as_vec3(),
                caliber: round.gun_caliber() as f32,
                round: round.name.clone(),
                carrier,
            });
            commands.spawn(Projectile::new(owner, round, gun.penetrator(discharge.round), shot, discharge.tracer, dice.roll()));
        }
    }
}
