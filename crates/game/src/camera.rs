//! Cámara en tercera persona: sigue al tanque, se puede girar libremente y vuelve sola detrás al avanzar.

use avian3d::prelude::*;
use bevy::prelude::*;

use map::noise::fbm;

use crate::{
    binoculars::{self, Binoculars, Eyepiece},
    controls::{CameraInput, Player},
    damage::Dying,
    physics::Layer,
    sight::{self, Sight, angles},
    terrain::Terrain,
    vehicle::{
        Tank, Turret, VehicleState,
        turret::{angle_difference, wrap_angle},
    },
};

/// Giro y elevación en radianes (en el mundo) y distancia al tanque en metros. Solo la tiene la cámara del jugador: sirve para
/// distinguirla de la del recuadro de impactos.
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
    /// Inclinación del casco hacia donde mira la cámara, suavizada, en radianes.
    slope: f32,
}

/// Elevación de la cámara en su posición original, en radianes. La altura y la distancia están en la ficha de cada tanque.
pub const REST_PITCH: f32 = 0.20;

/// Cuánto más arriba del centro de la pantalla está la mira, en radianes. Así el tanque no la tapa y, con la cámara en
/// su posición original, se apunta a lo lejos y no al suelo de adelante.
const AIM_LIFT: f32 = 0.15;

/// Dirección a la que apunta la mira para una cámara dada.
pub fn aim_direction(view: &Transform) -> Vec3 {
    view.rotation * Quat::from_rotation_x(AIM_LIFT) * Vec3::NEG_Z
}

/// Cuánto sube (positivo) o baja el plano del casco hacia donde mira la cámara, en radianes.
pub fn hull_slope(hull: Quat, yaw: f32) -> f32 {
    let up = hull * Vec3::Y;
    let ahead = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
    // Con el tanque volcado no hay plano que valga.
    (-up.dot(ahead) / up.y.max(0.3)).atan().clamp(-0.7, 0.7)
}

/// Inclinación mínima y máxima de la cámara para que la mira quede dentro del recorrido del cañón (en grados, respecto
/// del casco).
fn pitch_limits((lowest, highest): (f32, f32), slope: f32) -> (f32, f32) {
    (AIM_LIFT - highest.to_radians() - slope, AIM_LIFT - lowest.to_radians() - slope)
}

/// Sacudón por una explosión cercana, en metros. Mueve la cámara pero no la puntería.
#[derive(Resource, Default)]
pub struct Shake(pub f32);

/// Todo lo que ubica la cámara en este cuadro. Lo que se dibuja según la vista va después.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CameraSet;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shake>().init_resource::<Sight>().init_resource::<Binoculars>().add_systems(
            Update,
            (
                binoculars::raise,
                sight::toggle,
                follow,
                aim,
                sight::lase,
                sight::look_through,
                binoculars::measure,
                binoculars::look_through,
            )
                .chain()
                .in_set(CameraSet),
        );
    }
}

/// Acomoda la cámara en tercera persona para que la mira quede sobre un punto. `focus` es a dónde mira, en el tanque.
pub fn orbit_towards(orbit: &mut Orbit, focus: Vec3, point: Vec3) {
    // La cámara se corre al girar, así que se corrige unas veces.
    for _ in 0..4 {
        let backward = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0) * Vec3::Z;
        let (yaw, pitch) = angles(point - (focus + backward * orbit.distance));
        (orbit.yaw, orbit.pitch) = (yaw, AIM_LIFT - pitch);
    }
}

/// Giro de la cámara que la deja detrás de un tanque con esta orientación.
pub fn yaw_behind(rotation: Quat) -> f32 {
    let ahead = rotation * Vec3::NEG_Z;
    f32::atan2(-ahead.x, -ahead.z)
}

#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
pub fn follow(
    time: Res<Time>,
    input: Res<CameraInput>,
    fixed: Option<Res<FixedView>>,
    eyepiece: Eyepiece,
    terrain: Res<Terrain>,
    spatial: SpatialQuery,
    player: Query<(Entity, &VehicleState, Option<&Tank>), With<Player>>,
    transforms: Query<&Transform, Without<Orbit>>,
    mut shake: ResMut<Shake>,
    camera: Single<(&mut Orbit, &mut Follow, &mut Transform)>,
) {
    if eyepiece.up() {
        return;
    }
    let dt = time.delta_secs();
    let (mut orbit, mut follow, mut transform) = camera.into_inner();
    let Ok((player, state, tank)) = player.single() else { return };
    // Destruido ya no tiene ficha, pero se puede seguir mirando alrededor.
    let (height, elevation) = tank.map_or((2.2, (-10.0, 20.0)), |Tank(spec)| (spec.camera.0, spec.turret.elevation));
    let target = fixed.as_ref().map_or(player, |fixed| fixed.0);
    let Ok(tank) = transforms.get(target) else { return };

    if fixed.is_none() {
        // La mira no pasa de donde llega el cañón. La inclinación del casco se suaviza para que los baches no la muevan.
        let slope = hull_slope(tank.rotation, orbit.yaw);
        follow.slope += (slope - follow.slope) * (1.0 - (-dt * 3.0).exp());
        let limits = pitch_limits(elevation, follow.slope);
        follow.recentering |= input.recenter;
        // Mientras vuelve no se atiende al stick: al apretarlo siempre se mueve un poco y cancelaba el regreso.
        let look = if follow.recentering { Vec2::ZERO } else { input.look };
        orbit.yaw = wrap_angle(orbit.yaw + look.x);
        orbit.pitch += look.y;
        follow.idle = if input.look.length_squared() > 1e-9 { 0.0 } else { follow.idle + dt };
        let speed = state.motion.speed;
        let auto = follow.idle > 2.0 && speed > 1.0;
        if auto || follow.recentering {
            let rate = if follow.recentering { 8.0 } else { 0.9 * (speed / 5.0).min(1.0) };
            let gap = angle_difference(yaw_behind(tank.rotation), orbit.yaw);
            orbit.yaw = wrap_angle(orbit.yaw + gap * (1.0 - (-dt * rate).exp()));
            if follow.recentering {
                let rise = REST_PITCH.clamp(limits.0, limits.1) - orbit.pitch;
                orbit.pitch += rise * (1.0 - (-dt * rate).exp());
                if gap.abs() < 0.02 && rise.abs() < 0.01 {
                    follow.recentering = false;
                }
            }
        }
        orbit.pitch = orbit.pitch.clamp(limits.0, limits.1);
    }

    // El punto de mira acompaña con un poco de retraso en altura, para que los baches se vean en el tanque y no en la cámara.
    let goal = tank.translation + Vec3::Y * if fixed.is_some() { 1.15 } else { height };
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
    // Una carcasa es parte del suelo: en las vistas fijas la cámara empezaría adentro y no podría salir.
    let blocked = Dir3::new(backward).ok().filter(|_| fixed.is_none()).and_then(|direction| {
        spatial.cast_shape(&probe, focus, Quat::IDENTITY, direction, &config, &SpatialQueryFilter::from_mask(Layer::Ground))
    });
    let free = blocked.map_or(orbit.distance, |hit| hit.distance.max(1.5));
    // Se acerca de golpe para no atravesar nada y se aleja suave.
    follow.arm = if free < follow.arm || fixed.is_some() { free } else { follow.arm + (free - follow.arm) * blend(4.0) };
    let mut eye = focus + backward * follow.arm;
    if shake.0 > 1e-3 {
        let t = time.elapsed_secs() * 14.0;
        eye += Vec3::new(fbm(t, 0.0, 2, 1), fbm(t, 9.0, 2, 2), fbm(t, 18.0, 2, 3)) * shake.0;
        shake.0 *= (-dt * 3.5).exp();
    }
    eye.y = eye.y.max(terrain.height(eye.x, eye.z) + 0.4);
    // Si el suelo la levanta, la cámara conserva la dirección: así el terreno no desvía la puntería.
    *transform = Transform::from_translation(eye).with_rotation(Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0));
}

/// La torreta del jugador busca el punto que está debajo de la mira.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn aim(
    fixed: Option<Res<FixedView>>,
    eyepiece: Eyepiece,
    spatial: SpatialQuery,
    camera: Single<(&Transform, &Follow), With<Orbit>>,
    bodies: Query<&ColliderOf>,
    mut player: Query<(Entity, &mut Turret), (With<Player>, Without<Dying>)>,
) {
    if fixed.is_some() || eyepiece.up() {
        return;
    }
    let (view, follow) = *camera;
    for (tank, mut turret) in &mut player {
        // Empieza a buscar a la altura del propio tanque: lo que está entre él y la cámara no cuenta.
        let direction = Dir3::new(aim_direction(view)).unwrap_or(Dir3::NEG_Z);
        let origin = view.translation + direction * follow.arm;
        let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Tank]);
        let own = |collider: Entity| bodies.get(collider).is_ok_and(|body| body.body == tank);
        let hit = spatial.cast_ray_predicate(origin, direction, 3000.0, true, &filter, &|entity| !own(entity));
        let distance = hit.map_or(1500.0, |hit| hit.distance);
        turret.target = Some(origin + direction * distance);
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::{
        physics::{GroundPlugin, PhysicsCorePlugin},
        vehicle::{VehiclePlugin, spawn_body, spec::TankSpec},
    };

    /// Empujar la mira a fondo hacia arriba y hacia abajo la deja justo en el límite del cañón, también en una pendiente.
    #[test]
    fn the_sight_stops_where_the_gun_does() {
        for tilt in [0.0, 0.2] {
            let hull = Quat::from_rotation_x(tilt);
            let slope = hull_slope(hull, 0.0);
            assert!((slope - tilt).abs() < 1e-3, "{slope}");
            let (top, bottom) = pitch_limits((-9.5, 20.0), slope);
            for (pitch, expected) in [(top, 20.0f32), (bottom, -9.5)] {
                let view = Transform::from_rotation(Quat::from_rotation_x(-pitch));
                let local = hull.inverse() * aim_direction(&view);
                assert!((local.y.asin().to_degrees() - expected).abs() < 0.05);
            }
        }
    }

    /// Apretar el stick derecho deja la cámara en su lugar original aunque el pulgar lo mueva al apretar.
    #[test]
    fn recenter_returns_to_the_original_view() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin))
            .add_plugins((PhysicsCorePlugin, VehiclePlugin, CameraPlugin, GroundPlugin))
            .insert_resource(Terrain::default())
            .insert_resource(CameraInput::default())
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)));
        app.finish();
        app.cleanup();
        app.update();
        let place = app.world().resource::<Terrain>().resting_transform(0.0, 0.0, 0.6, 1.4);
        let tank = spawn_body(&mut app.world_mut().commands(), Arc::new(TankSpec::panzer_ii()), place, 0.0);
        app.world_mut().flush();
        app.world_mut().entity_mut(tank).insert(Player);
        let start = Orbit { yaw: 3.0, pitch: 0.9, distance: 10.0 };
        let camera = app.world_mut().spawn((start, Follow::default(), Transform::default())).id();
        app.update();
        for frame in 0..90 {
            let look = if frame < 20 { Vec2::new(0.01, -0.02) } else { Vec2::ZERO };
            app.insert_resource(CameraInput { look, recenter: frame == 0, ..default() });
            app.update();
        }
        let orbit = app.world().get::<Orbit>(camera).unwrap();
        let behind = yaw_behind(app.world().get::<Transform>(tank).unwrap().rotation);
        assert!(angle_difference(orbit.yaw, behind).abs() < 0.05, "giro {} contra {behind}", orbit.yaw);
        assert!((orbit.pitch - REST_PITCH).abs() < 0.03, "elevación {}", orbit.pitch);
    }
}
