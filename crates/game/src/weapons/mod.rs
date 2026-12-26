//! Armas del tanque: puntería, disparo, vuelo de los proyectiles e impactos.

pub mod effects;
pub mod gun;
pub mod projectile;
#[cfg(test)]
mod tests;

use avian3d::prelude::*;
use ballistics::{Environment, Shot, Weapon, scatter};
use bevy::prelude::*;

use crate::vehicle::{
    Tank, Turret,
    spec::TankSpec,
    turret::{aim_turrets, gun_pose, move_turret_colliders},
};
use gun::Gun;
pub use projectile::{Impact, Projectile, Surface};

/// Distancia a la que se cruzan la ametralladora y el cañón, en metros. ESTIMADO.
const CONVERGENCE: f32 = 300.0;

pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Weather>().init_resource::<Dice>().add_message::<Fired>().add_message::<Impact>().add_systems(
            FixedUpdate,
            (
                lay_guns.before(aim_turrets),
                (operate_guns, projectile::fly).chain().after(aim_turrets).after(move_turret_colliders),
            ),
        );
    }
}

/// Aire y viento del mapa.
#[derive(Resource, Default)]
pub struct Weather(pub Environment);

/// Azar con semilla fija: la misma partida da los mismos tiros.
#[derive(Resource)]
pub struct Dice(u64);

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
}

impl Armament {
    pub fn panzer_ii() -> Self {
        let environment = Environment::default();
        Self { cannon: Gun::new(Weapon::kwk_30(), &environment), coaxial: Gun::new(Weapon::mg_34(), &environment) }
    }
}

/// Lo que pide el artillero.
#[derive(Component, Default)]
pub struct Trigger {
    pub cannon: bool,
    pub coaxial: bool,
    pub select: Option<usize>,
    pub cycle: i32,
    pub reload: bool,
}

/// Salió un tiro.
#[derive(Message)]
pub struct Fired {
    pub muzzle: Vec3,
    pub direction: Vec3,
    pub caliber: f32,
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
        let table = armament.cannon.table();
        let range = (target.distance(position.0) as f64).min(table.max_range());
        turret.superelevation = table.at(range).map_or(0.0, |solution| solution.elevation as f32);
    }
}

fn operate_guns(
    mut commands: Commands,
    time: Res<Time>,
    mut dice: ResMut<Dice>,
    mut fired: MessageWriter<Fired>,
    mut tanks: Query<(Entity, &Tank, &Turret, &mut Armament, &mut Trigger, Forces)>,
) {
    for (owner, Tank(spec), turret, mut armament, mut trigger, mut forces) in &mut tanks {
        if let Some(round) = trigger.select.take() {
            armament.cannon.select(round);
        }
        match std::mem::take(&mut trigger.cycle) {
            0 => {}
            step => armament.cannon.cycle(step),
        }
        if std::mem::take(&mut trigger.reload) {
            armament.cannon.reload();
            armament.coaxial.reload();
        }
        let place = Transform::from_translation(forces.position()).with_rotation(forces.rotation());
        let muzzles = muzzles(spec, turret, place);
        let armament = &mut *armament;
        let guns = [(&mut armament.cannon, trigger.cannon), (&mut armament.coaxial, trigger.coaxial)];
        for ((gun, pulled), (muzzle, axis)) in guns.into_iter().zip(muzzles) {
            let Some(discharge) = gun.update(time.delta_secs_f64(), pulled) else { continue };
            let round = &gun.weapon.rounds[discharge.round];
            let carrier = forces.velocity_at_point(muzzle);
            let direction = scatter(axis.as_dvec3(), gun.weapon.dispersion, dice.normal());
            let shot = Shot::fire(round, muzzle.as_dvec3(), direction, carrier.as_dvec3());
            // El retroceso: el mismo impulso que se lleva el proyectil, al revés.
            forces.apply_linear_impulse_at_point(-axis * (round.mass * round.muzzle_velocity) as f32, muzzle);
            fired.write(Fired { muzzle, direction: direction.as_vec3(), caliber: round.caliber as f32, carrier });
            commands.spawn(Projectile::new(owner, round, shot, discharge.tracer, dice.roll()));
        }
    }
}
