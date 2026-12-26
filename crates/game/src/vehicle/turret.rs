//! Torreta y cañón: giran a su velocidad real y son sólidos, así que también chocan.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::dynamics::Tank;
use crate::physics::tank_layers;

/// Orientación respecto del casco, en radianes. `yaw` positivo hacia la izquierda, `pitch` positivo hacia arriba.
#[derive(Component, Default, Debug)]
pub struct Turret {
    pub yaw: f32,
    pub pitch: f32,
    /// Punto del mundo al que se quiere apuntar.
    pub target: Option<Vec3>,
    pub yaw_speed: f32,
    pub pitch_speed: f32,
}

#[derive(Component)]
pub struct TurretBody;
#[derive(Component)]
pub struct GunBody;

pub fn spawn_turret(commands: &mut Commands, tank: Entity, spec: &super::spec::TankSpec, yaw: f32) {
    let turret = &spec.turret;
    let (x, length, radius) = turret.barrel;
    let barrel = Collider::capsule_endpoints(radius, Vec3::new(x, 0.0, 0.0), Vec3::new(x, 0.0, radius - length));
    commands.entity(tank).insert(Turret { yaw, ..default() }).with_children(|tank| {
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

pub fn aim_turrets(time: Res<Time>, mut tanks: Query<(&Tank, &Position, &Rotation, &mut Turret)>) {
    let dt = time.delta_secs();
    for (Tank(spec), position, rotation, mut turret) in &mut tanks {
        let ficha = &spec.turret;
        (turret.yaw_speed, turret.pitch_speed) = (0.0, 0.0);
        let Some(target) = turret.target else { continue };
        let pivot = Vec3::from(ficha.pivot) + Vec3::Y * ficha.gun_pivot.1;
        let local = rotation.0.inverse() * (target - position.0) - pivot;
        let yaw = f32::atan2(-local.x, -local.z);
        let pitch = f32::atan2(local.y, local.xz().length());

        let step = ficha.traverse_speed.to_radians() * dt;
        let turn = angle_difference(yaw, turret.yaw).clamp(-step, step);
        turret.yaw = wrap_angle(turret.yaw + turn);
        turret.yaw_speed = turn / dt;

        let step = ficha.elevation_speed.to_radians() * dt;
        let pitch = pitch.clamp(ficha.elevation.0.to_radians(), ficha.elevation.1.to_radians());
        let lift = (pitch - turret.pitch).clamp(-step, step);
        turret.pitch += lift;
        turret.pitch_speed = lift / dt;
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
