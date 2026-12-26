//! Cámara en tercera persona: sigue al tanque, se puede girar libremente y vuelve sola detrás al avanzar.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    controls::{CameraInput, Player},
    physics::Layer,
    terrain::Terrain,
    vehicle::{
        Turret, VehicleState,
        turret::{angle_difference, wrap_angle},
    },
};

/// Giro y elevación en radianes (en el mundo) y distancia al tanque en metros.
#[derive(Component, Clone, Copy)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

/// Mira a una entidad con ángulos fijos, sin control del jugador. Lo usa el modo de captura.
#[derive(Resource)]
pub struct FixedView(pub Entity);

/// Estado interno del seguimiento.
#[derive(Component, Default)]
pub struct Follow {
    focus: Option<Vec3>,
    /// Segundos desde la última vez que el jugador movió la cámara.
    idle: f32,
    /// Distancia actual, que se acorta si hay algo en el medio.
    arm: f32,
    recentering: bool,
}

/// Altura del punto que mira la cámara, sobre el suelo del tanque.
const FOCUS_HEIGHT: f32 = 2.1;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (follow, aim).chain());
    }
}

/// Giro de la cámara que la deja detrás de un tanque con esta orientación.
pub fn yaw_behind(rotation: Quat) -> f32 {
    let ahead = rotation * Vec3::NEG_Z;
    f32::atan2(-ahead.x, -ahead.z)
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn follow(
    time: Res<Time>,
    input: Res<CameraInput>,
    fixed: Option<Res<FixedView>>,
    terrain: Res<Terrain>,
    spatial: SpatialQuery,
    player: Query<(Entity, &VehicleState), With<Player>>,
    transforms: Query<&Transform, Without<Orbit>>,
    camera: Single<(&mut Orbit, &mut Follow, &mut Transform)>,
) {
    let dt = time.delta_secs();
    let (mut orbit, mut follow, mut transform) = camera.into_inner();
    let Ok((player, state)) = player.single() else { return };
    let target = fixed.as_ref().map_or(player, |fixed| fixed.0);
    let Ok(tank) = transforms.get(target) else { return };

    if fixed.is_none() {
        orbit.yaw = wrap_angle(orbit.yaw + input.look.x);
        orbit.pitch = (orbit.pitch + input.look.y).clamp(-0.30, 1.30);
        orbit.distance = (orbit.distance * input.zoom.exp()).clamp(5.0, 30.0);
        follow.idle = if input.look.length_squared() > 1e-9 { 0.0 } else { follow.idle + dt };
        follow.recentering = (follow.recentering || input.recenter) && follow.idle > 0.0;
        let speed = state.motion.speed;
        let auto = follow.idle > 2.0 && speed > 1.0;
        if auto || follow.recentering {
            let rate = if follow.recentering { 6.0 } else { 0.9 * (speed / 5.0).min(1.0) };
            let gap = angle_difference(yaw_behind(tank.rotation), orbit.yaw);
            orbit.yaw = wrap_angle(orbit.yaw + gap * (1.0 - (-dt * rate).exp()));
            if gap.abs() < 0.02 {
                follow.recentering = false;
            }
        }
    }

    // El punto de mira acompaña con un poco de retraso en altura, para que los baches se vean en el tanque y no en la cámara.
    let goal = tank.translation + Vec3::Y * if fixed.is_some() { 1.15 } else { FOCUS_HEIGHT };
    let previous = follow.focus.filter(|focus| focus.distance(goal) < 5.0 && fixed.is_none()).unwrap_or(goal);
    let blend = |rate: f32| 1.0 - (-dt * rate).exp();
    let focus = Vec3::new(
        previous.x + (goal.x - previous.x) * blend(18.0),
        previous.y + (goal.y - previous.y) * blend(7.0),
        previous.z + (goal.z - previous.z) * blend(18.0),
    );
    follow.focus = Some(focus);

    let backward = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0) * Vec3::Z;
    let probe = Collider::sphere(0.3);
    let config = ShapeCastConfig::from_max_distance(orbit.distance);
    let blocked = Dir3::new(backward).ok().and_then(|direction| {
        spatial.cast_shape(&probe, focus, Quat::IDENTITY, direction, &config, &SpatialQueryFilter::from_mask(Layer::Ground))
    });
    let free = blocked.map_or(orbit.distance, |hit| hit.distance.max(1.5));
    // Se acerca de golpe para no atravesar nada y se aleja suave.
    follow.arm = if free < follow.arm || fixed.is_some() { free } else { follow.arm + (free - follow.arm) * blend(4.0) };
    let mut eye = focus + backward * follow.arm;
    eye.y = eye.y.max(terrain.height(eye.x, eye.z) + 0.4);
    *transform = Transform::from_translation(eye).looking_at(focus, Vec3::Y);
}

/// La torreta del jugador busca el punto que está en el centro de la pantalla.
fn aim(
    fixed: Option<Res<FixedView>>,
    spatial: SpatialQuery,
    camera: Single<(&Transform, &Follow), With<Orbit>>,
    bodies: Query<&ColliderOf>,
    mut player: Query<(Entity, &mut Turret), With<Player>>,
) {
    if fixed.is_some() {
        return;
    }
    let (view, follow) = *camera;
    for (tank, mut turret) in &mut player {
        // Empieza a buscar más allá del propio tanque.
        let origin = view.translation + view.forward() * (follow.arm + 2.0);
        let own = |collider: Entity| bodies.get(collider).is_ok_and(|body| body.body == tank);
        let hit = spatial
            .cast_ray_predicate(origin, view.forward(), 3000.0, true, &SpatialQueryFilter::default(), &|entity| !own(entity));
        let distance = hit.map_or(1500.0, |hit| hit.distance);
        turret.target = Some(origin + view.forward() * distance);
    }
}
