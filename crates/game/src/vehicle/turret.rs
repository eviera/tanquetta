//! Torreta y cañón: giran a su velocidad real y son sólidos, así que también chocan.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::{Fitness, dynamics::Tank, spec::TurretSpec};
use crate::physics::tank_layers;

/// Orientación respecto del casco, en radianes. `yaw` positivo hacia la izquierda, `pitch` positivo hacia arriba.
#[derive(Component, Default, Debug, Clone, Copy)]
pub struct Turret {
    pub yaw: f32,
    pub pitch: f32,
    /// Punto del mundo al que se quiere apuntar.
    pub target: Option<Vec3>,
    /// Cuánto hay que tirar por encima del blanco para compensar la caída del proyectil, en radianes.
    pub superelevation: f32,
    /// Lo que le falta al cañón para llegar a donde se le pidió, en radianes.
    pub lag: f32,
    /// `yaw` y `pitch` en el paso anterior de la simulación.
    previous: (f32, f32),
    /// Orientación del casco en el paso anterior.
    hull: Option<Quat>,
}

impl Turret {
    /// La torreta entre el paso anterior y el actual, igual que se dibuja el casco. Sin esto el cañón tiembla al doblar.
    pub fn between_steps(&self, fraction: f32) -> Self {
        let (yaw, pitch) = self.previous;
        Self {
            yaw: wrap_angle(yaw + angle_difference(self.yaw, yaw) * fraction),
            pitch: pitch + (self.pitch - pitch) * fraction,
            ..*self
        }
    }

    /// La misma torreta con el cañón horizontal.
    pub fn level(&self) -> Self {
        Self { pitch: 0.0, ..*self }
    }
}

#[derive(Component)]
pub struct TurretBody;
#[derive(Component)]
pub struct GunBody;

pub fn spawn_turret(commands: &mut Commands, tank: Entity, spec: &super::spec::TankSpec, yaw: f32) {
    let turret = &spec.turret;
    let (x, length, radius) = turret.barrel;
    let barrel = Collider::capsule_endpoints(radius, Vec3::new(x, 0.0, 0.0), Vec3::new(x, 0.0, radius - length));
    commands.entity(tank).insert(Turret { yaw, previous: (yaw, 0.0), ..default() }).with_children(|tank| {
        tank.spawn((
            TurretBody,
            turret.shape.collider(),
            tank_layers(),
            Friction::new(0.3),
            Transform::from_translation(turret.pivot.into()).with_rotation(Quat::from_rotation_y(yaw)),
        ))
        .with_child((
            GunBody,
            barrel,
            tank_layers(),
            Friction::new(0.3),
            Transform::from_translation(turret.gun_pivot.into()),
        ));
    });
}

/// Posición y orientación del eje de elevación del cañón para un tanque ubicado en `tank`.
pub fn gun_pose(spec: &TurretSpec, turret: &Turret, tank: Transform) -> Transform {
    tank * Transform::from_translation(spec.pivot.into()).with_rotation(Quat::from_rotation_y(turret.yaw))
        * Transform::from_translation(spec.gun_pivot.into()).with_rotation(Quat::from_rotation_x(turret.pitch))
}

pub fn aim_turrets(time: Res<Time>, mut tanks: Query<(&Tank, &Position, &Rotation, &Fitness, &mut Turret)>) {
    let dt = time.delta_secs();
    for (Tank(spec), position, rotation, fitness, mut turret) in &mut tanks {
        let ficha = &spec.turret;
        turret.previous = (turret.yaw, turret.pitch);
        let hull = turret.hull.replace(rotation.0).unwrap_or(rotation.0);
        // Trabada, o sin quien la gire, la torreta va para donde va el casco.
        if ficha.holds_aim && fitness.traverse > 0.0 {
            // Descuenta lo que giró el casco sobre su propio eje vertical.
            let turned = hull.inverse() * rotation.0;
            turret.yaw = wrap_angle(turret.yaw - 2.0 * f32::atan2(turned.y, turned.w));
        }
        let Some(target) = turret.target else { continue };
        let pivot = Vec3::from(ficha.pivot) + Vec3::Y * ficha.gun_pivot.1;
        let offset = target - (position.0 + rotation.0 * pivot);
        // La caída es vertical en el mundo, aunque el tanque esté inclinado.
        let level = offset.xz().length();
        let slope = (offset.y / level.max(0.1)).atan();
        let raised = offset + Vec3::Y * level * ((slope + turret.superelevation).tan() - slope.tan());
        let local = rotation.0.inverse() * raised;
        // El cañón está a un costado y adelante del eje de la torreta: es el caño el que tiene que apuntar al blanco.
        let distance = local.xz().length().max(1.0);
        let side = ficha.gun_pivot.0 + ficha.barrel.0;
        let yaw = f32::atan2(-local.x, -local.z) + (side / distance).asin();
        let pitch = f32::atan2(local.y, (distance * distance - side * side).sqrt() + ficha.gun_pivot.2);

        let step = ficha.traverse_speed.to_radians() * fitness.traverse * dt;
        let turn = angle_difference(yaw, turret.yaw).clamp(-step, step);
        turret.yaw = wrap_angle(turret.yaw + turn);

        let step = ficha.elevation_speed.to_radians() * fitness.elevation * dt;
        let within = pitch.clamp(ficha.elevation.0.to_radians(), ficha.elevation.1.to_radians());
        let lift = (within - turret.pitch).clamp(-step, step);
        turret.pitch += lift;
        // Contra el ángulo pedido y no contra el posible: si el cañón no llega, el blanco no está en la mira.
        turret.lag = angle_difference(yaw, turret.yaw).hypot(pitch - turret.pitch);
    }
}

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn move_turret_colliders(
    tanks: Query<&Turret, Changed<Turret>>,
    mut turrets: Query<(&ChildOf, &mut Transform), (With<TurretBody>, Without<GunBody>)>,
    mut guns: Query<(&ChildOf, &mut Transform), With<GunBody>>,
) {
    for (parent, mut transform) in &mut guns {
        if let Ok((turret, _)) = turrets.get(parent.0)
            && let Ok(turret) = tanks.get(turret.0)
        {
            transform.rotation = Quat::from_rotation_x(turret.pitch);
        }
    }
    for (parent, mut transform) in &mut turrets {
        if let Ok(turret) = tanks.get(parent.0) {
            transform.rotation = Quat::from_rotation_y(turret.yaw);
        }
    }
}

pub fn wrap_angle(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

pub fn angle_difference(to: f32, from: f32) -> f32 {
    wrap_angle(to - from)
}
