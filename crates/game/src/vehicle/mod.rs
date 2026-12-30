//! Vehículos con orugas: ficha, transmisión, contacto con el suelo, torreta y piezas móviles.

pub mod drivetrain;
pub mod dynamics;
mod fitness;
pub mod spec;
#[cfg(test)]
mod tests;
pub mod turret;
pub mod visuals;

use std::sync::Arc;

use avian3d::prelude::*;
use bevy::prelude::*;

pub use drivetrain::Driver;
pub use dynamics::{Tank, VehicleState};
pub use fitness::Fitness;
use spec::{Soil, TankSpec};
pub use turret::Turret;

use crate::physics::tank_layers;

/// Simulación, sin nada gráfico.
pub struct VehiclePlugin;

impl Plugin for VehiclePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Soil::load())
            .add_systems(FixedUpdate, dynamics::drive_tanks)
            // Después de mover los cuerpos: si no, al doblar la torreta corrige siempre con un paso de atraso.
            .add_systems(
                FixedPostUpdate,
                (turret::aim_turrets, turret::move_turret_colliders).chain().after(PhysicsSystems::Last),
            );
    }
}

/// Crea el cuerpo físico de un tanque. El modelo visual se agrega aparte.
pub fn spawn_body(commands: &mut Commands, spec: Arc<TankSpec>, transform: Transform, turret_yaw: f32) -> Entity {
    let tank = commands
        .spawn((
            Name::new(spec.name.clone()),
            RigidBody::Dynamic,
            spec.hull_collider(),
            spec.mass_properties(),
            tank_layers(),
            Friction::new(0.35),
            Restitution::new(0.05),
            SleepingDisabled,
            TransformInterpolation,
            transform,
            Driver::default(),
            VehicleState::default(),
            Tank(spec.clone()),
        ))
        .id();
    let slippery = Friction::new(0.0).with_combine_rule(CoefficientCombine::Min);
    commands.entity(tank).with_child((spec.tracks_collider(), tank_layers(), slippery, Transform::default()));
    turret::spawn_turret(commands, tank, &spec, turret_yaw);
    tank
}
