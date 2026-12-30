//! Los binoculares del comandante: se mira para cualquier lado, con aumento variable, mientras el cañón sigue apuntando a donde estaba.
//!
//! Al ponérselos se mira para donde el comandante acaba de cantar algo; si no cantó nada, para donde se estaba apuntando. Al sacárselos la
//! cámara queda mirando a ese mismo lugar, y si se pasa directo a la mira, la torreta gira hacia ahí.
//!
//! La escala está en milésimas (de 6400 en el círculo): algo de 1 m a 1.000 m ocupa una. Un Sherman de frente mide 2,6 m, así que si ocupa
//! 3 está a unos 900 m. En el Abrams, además, la distancia la da un láser.

use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};

use map::noise::fbm;

use crate::{
    ai::eyes,
    camera::{CameraSet, FixedView, Follow, Orbit, Shake, orbit_towards},
    commander::Commander,
    controls::{CameraInput, Player, Raise},
    damage::Dying,
    lang::Lang,
    physics::Layer,
    sight::{self, Sight, angles, direction},
    vehicle::{Tank, Turret, spec::BinocularsSpec, turret::wrap_angle},
    weapons::{Armament, projectile::Scene},
};

/// Cuánto cambia el aumento con cada punto de la rueda o de la cruceta.
const STEP: f32 = 1.1;
/// Cuánto se mueve la vista respecto de la tercera persona, además de lo que ya la frena el aumento.
const LOOK: f32 = 0.7;
/// Hasta dónde se puede bajar y subir la vista, en radianes.
const LOWEST: f32 = -0.45;
const HIGHEST: f32 = 0.7;
/// Temblor de las manos, en radianes: con el tanque quieto y lo que se suma andando rápido. ESTIMADO.
const TREMBLE: f32 = 0.0005;
const JOLT: f32 = 0.0022;
/// Segundos entre dos mediciones del láser.
const PULSE: f32 = 1.0;
/// Metros a los que se supone que está lo que se mira cuando no hay nada, como el cielo.
const FAR: f32 = 1500.0;
/// Si se apuntaba a algo más cerca que esto, casi siempre el suelo, se empieza mirando al horizonte.
const NEAR: f32 = 150.0;
/// Son los de `tools/textures/build_binoculars.py`: ancho de la imagen del borde respecto de su alto, milésimas que abarca la escala y su
/// alto respecto del ancho.
const SHAPE: f32 = 1.5;
const MARKS_SPAN: f32 = 120.0;
const MARKS_SHAPE: f32 = 0.25;

#[derive(Resource, Default)]
pub struct Binoculars {
    pub active: bool,
    /// Hacia dónde se mira, en el mundo y en radianes.
    yaw: f32,
    pitch: f32,
    /// Aumento pedido y el que se ve, que lo sigue de a poco. Se conserva de una vez a la otra; en cero, todavía no se usaron.
    wanted: f32,
    zoom: f32,
    /// Lo del láser: segundos hasta el próximo pulso, y metros.
    pulse: f32,
    range: Option<f32>,
}

impl Binoculars {
    fn ahead(&self) -> Vec3 {
        direction(self.yaw, self.pitch)
    }

    /// Los baja y devuelve el lente de la cámara.
    pub fn lower(&mut self, projection: &mut Projection) {
        if std::mem::take(&mut self.active) {
            sight::bare_eye(projection);
        }
    }
}

impl BinocularsSpec {
    /// Campo de visión con un aumento, en grados.
    fn field(&self, zoom: f32) -> f32 {
        self.apparent / zoom
    }

    /// El nivel que sigue a un aumento; después del último, el primero. Son el menor, el de siempre, uno intermedio y el mayor.
    fn next_level(&self, zoom: f32) -> f32 {
        let (closest, farthest) = self.zoom;
        let levels = [closest, self.usual, (self.usual * farthest).sqrt().round(), farthest];
        // Con la rueda se queda en cualquier lado: el que está casi encima no cuenta.
        levels.into_iter().find(|&level| level > zoom * 1.04).unwrap_or(closest)
    }
}

/// Si se está mirando por la mira o por los binoculares.
#[derive(SystemParam)]
pub struct Eyepiece<'w> {
    pub sight: Res<'w, Sight>,
    pub binoculars: Res<'w, Binoculars>,
}

impl Eyepiece<'_> {
    pub fn up(&self) -> bool {
        self.sight.active || self.binoculars.active
    }
}

/// Se los pone y se los saca.
#[expect(clippy::type_complexity, clippy::too_many_arguments, reason = "sistema de Bevy")]
pub fn raise(
    input: Res<CameraInput>,
    fixed: Option<Res<FixedView>>,
    spatial: SpatialQuery,
    bodies: Query<&ColliderOf>,
    commander: Option<ResMut<Commander>>,
    mut sight: ResMut<Sight>,
    mut binoculars: ResMut<Binoculars>,
    mut player: Query<(Entity, &Tank, &mut Turret, &Transform, Option<&mut Armament>), (With<Player>, Without<Dying>)>,
    camera: Single<(&mut Orbit, &mut Follow, Option<&mut Projection>)>,
) {
    let (mut orbit, mut follow, projection) = camera.into_inner();
    let mut unused = Projection::default();
    let projection = projection.map_or(&mut unused, |projection| projection.into_inner());
    let Ok((owner, Tank(spec), mut turret, place, armament)) = player.single_mut() else {
        // Lo destruyeron mientras miraba.
        if binoculars.active {
            binoculars.lower(projection);
        }
        return;
    };
    let up = match input.binoculars {
        Some(Raise::Toggle) => !binoculars.active,
        Some(Raise::Up) => true,
        Some(Raise::Down) => false,
        // Pedir la mira los baja.
        None => binoculars.active && !input.sight,
    };
    if up == binoculars.active || fixed.is_some() {
        return;
    }
    let eye = eyes(spec, *place);
    if up {
        if sight.active {
            sight.leave(projection);
            if let Some(mut armament) = armament {
                armament.sight = None;
            }
        }
        let pointed = commander.and_then(|mut commander| commander.pointing(eye));
        let toward = pointed.or(turret.target).map_or(place.rotation * Vec3::NEG_Z, |point| point - eye);
        (binoculars.yaw, binoculars.pitch) = angles(toward);
        if pointed.is_none() && toward.length() < NEAR {
            binoculars.pitch = binoculars.pitch.max(0.0);
        }
        let (closest, farthest) = spec.binoculars.zoom;
        let zoom = if binoculars.wanted > 0.0 { binoculars.wanted } else { spec.binoculars.usual };
        binoculars.wanted = zoom.clamp(closest, farthest);
        (binoculars.active, binoculars.zoom) = (true, binoculars.wanted);
        (binoculars.pulse, binoculars.range) = (0.0, None);
        return;
    }
    // Lo que tenía en el centro pasa a ser a lo que se apunta.
    let ahead = binoculars.ahead();
    let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Tank]);
    let other = |collider: Entity| bodies.get(collider).is_ok_and(|body| body.body != owner);
    let toward = Dir3::new(ahead).unwrap_or(Dir3::NEG_Z);
    let hit = spatial.cast_ray_predicate(eye, toward, 3000.0, true, &filter, &other);
    let point = eye + ahead * hit.map_or(FAR, |hit| hit.distance);
    turret.target = Some(point);
    *follow = Follow::default();
    orbit_towards(&mut orbit, place.translation + Vec3::Y * spec.camera.0, point);
    binoculars.lower(projection);
}

/// Mueve la vista y el aumento, y pone la cámara en los ojos del comandante.
#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
pub fn look_through(
    time: Res<Time>,
    input: Res<CameraInput>,
    mut shake: ResMut<Shake>,
    mut binoculars: ResMut<Binoculars>,
    player: Query<(&Tank, &Transform, &LinearVelocity), (With<Player>, Without<Orbit>)>,
    camera: Single<(&mut Transform, Option<&Camera>, Option<&mut Projection>), With<Orbit>>,
) {
    if !binoculars.active {
        return;
    }
    let Ok((Tank(spec), place, velocity)) = player.single() else { return };
    let (closest, farthest) = spec.binoculars.zoom;
    binoculars.wanted = (binoculars.wanted * STEP.powi(input.zoom + input.wheel)).clamp(closest, farthest);
    if input.recenter {
        binoculars.wanted = spec.binoculars.next_level(binoculars.wanted);
    }
    let dt = time.delta_secs();
    let ease = 1.0 - (-dt * 14.0).exp();
    binoculars.zoom += (binoculars.wanted - binoculars.zoom) * ease;

    // Con más aumento, el mismo toque mueve menos.
    let field = spec.binoculars.field(binoculars.zoom);
    let look = input.look * LOOK * field / 45.0;
    binoculars.yaw = wrap_angle(binoculars.yaw + look.x);
    binoculars.pitch = (binoculars.pitch - look.y).clamp(LOWEST, HIGHEST);

    let t = time.elapsed_secs() * 1.3;
    let shiver = TREMBLE + JOLT * (velocity.0.length() / 8.0).min(1.0) + shake.0 * 0.03;
    shake.0 *= (-dt * 3.5).exp();
    let (yaw, pitch) = (binoculars.yaw + fbm(t, 3.0, 2, 5) * shiver, binoculars.pitch + fbm(t, 12.0, 2, 6) * shiver);
    let (mut view, camera, projection) = camera.into_inner();
    *view = Transform::from_translation(eyes(spec, *place)).looking_to(direction(yaw, pitch), Vec3::Y);
    if let Some(mut projection) = projection
        && let Projection::Perspective(lens) = &mut *projection
    {
        let size = camera.and_then(Camera::logical_viewport_size).unwrap_or(Vec2::ONE);
        lens.fov = 2.0 * sight::half_height(field, size).atan();
    }
}

/// El láser de los modernos.
pub fn measure(
    time: Res<Time>,
    mut binoculars: ResMut<Binoculars>,
    mut scene: Scene,
    player: Query<(Entity, &Tank, &Transform), With<Player>>,
) {
    let Ok((owner, Tank(spec), place)) = player.single() else { return };
    let Some(reach) = spec.binoculars.laser.filter(|_| binoculars.active) else { return };
    binoculars.pulse -= time.delta_secs();
    if binoculars.pulse > 0.0 {
        return;
    }
    binoculars.pulse = PULSE;
    let eye = eyes(spec, *place);
    let contact = scene.sweep(eye, eye + binoculars.ahead() * reach, Some(owner), false);
    binoculars.range = contact.map(|contact| contact.point.distance(eye));
}

#[derive(Component)]
struct Reading;

/// Lo que se dibuja encima de la imagen.
pub struct BinocularsHudPlugin;

impl Plugin for BinocularsHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(Update, draw.after(CameraSet));
    }
}

#[derive(Component)]
struct Frame;

#[derive(Component, Clone, Copy)]
enum Piece {
    Rim,
    Marks,
    Reading,
}

fn spawn(mut commands: Commands, assets: Res<AssetServer>) {
    let free = Node { position_type: PositionType::Absolute, ..default() };
    let image = |file: &str| ImageNode::new(assets.load(format!("textures/hud/{file}.png")));
    commands
        .spawn((
            Frame,
            Node { width: percent(100), height: percent(100), overflow: Overflow::clip(), ..free.clone() },
            // Detrás de los demás indicadores.
            GlobalZIndex(-1),
            Visibility::Hidden,
        ))
        .with_children(|frame| {
            frame.spawn((Piece::Marks, image("binoculars_marks"), free.clone()));
            // El contorno, enorme, tapa todo lo que queda afuera.
            let around = Outline::new(px(4000), px(-1), Color::srgb_u8(4, 5, 3));
            frame.spawn((Piece::Rim, image("binoculars_rim"), free.clone(), around));
            frame.spawn((Piece::Reading, Node { justify_content: JustifyContent::Center, ..free })).with_child((
                Reading,
                Text::default(),
                TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(17.0)),
                TextColor(Color::srgba(1.0, 0.94, 0.83, 0.9)),
            ));
        });
}

fn draw(
    binoculars: Res<Binoculars>,
    lang: Res<Lang>,
    player: Query<&Tank, With<Player>>,
    camera: Single<&Camera, With<Orbit>>,
    mut frame: Single<&mut Visibility, With<Frame>>,
    mut pieces: Query<(&Piece, &mut Node)>,
    mut text: Single<&mut Text, With<Reading>>,
) {
    frame.set_if_neq(if binoculars.active { Visibility::Inherited } else { Visibility::Hidden });
    let Some(screen) = camera.logical_viewport_size().filter(|_| binoculars.active) else { return };
    let Ok(Tank(spec)) = player.single() else { return };
    let (side, center) = (sight::field(screen), screen / 2.0);
    // Puntos de pantalla por unidad de tangente.
    let scale = center.y / sight::half_height(spec.binoculars.field(binoculars.zoom), screen);
    text.set_if_neq(Text(reading(binoculars.zoom, binoculars.range, *lang)));
    for (piece, mut node) in &mut pieces {
        let (middle, size) = match piece {
            Piece::Rim => (center, Vec2::new(side * SHAPE, side)),
            Piece::Marks => {
                let width = scale * (MARKS_SPAN * std::f32::consts::TAU / 6400.0).tan();
                (center, Vec2::new(width, width * MARKS_SHAPE))
            }
            // Abajo, en el hueco entre los dos círculos.
            Piece::Reading => (center + Vec2::Y * side * 0.475, Vec2::new(300.0, 20.0)),
        };
        (node.width, node.height) = (px(size.x), px(size.y));
        (node.left, node.top) = (px(middle.x - size.x / 2.0), px(middle.y - size.y / 2.0));
    }
}

/// El aumento, de a medio punto, y la distancia si la mide un láser.
fn reading(zoom: f32, range: Option<f32>, lang: Lang) -> String {
    let zoom = ((zoom * 2.0).round() / 2.0).to_string();
    let zoom = if lang == Lang::Spanish { zoom.replace('.', ",") } else { zoom };
    match range {
        Some(range) => format!("{zoom}×     {:.0} m", (range / 5.0).round() * 5.0),
        None => format!("{zoom}×"),
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::{
        camera::{CameraPlugin, aim_direction},
        physics::{GroundPlugin, PhysicsCorePlugin},
        terrain::Terrain,
        vehicle::{VehiclePlugin, spawn_body, spec::TankSpec},
        weapons::WeaponsPlugin,
    };

    /// Un Tiger quieto en el terreno, con la cámara detrás.
    fn setup() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin))
            .add_plugins((PhysicsCorePlugin, VehiclePlugin, WeaponsPlugin, CameraPlugin, GroundPlugin))
            .insert_resource(Terrain::default())
            .insert_resource(CameraInput::default())
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)));
        app.finish();
        app.cleanup();
        app.update();
        let place = app.world().resource::<Terrain>().resting_transform(0.0, 0.0, 0.6, 1.4);
        let tank = spawn_body(&mut app.world_mut().commands(), Arc::new(TankSpec::tiger()), place, 0.0);
        app.world_mut().flush();
        app.world_mut().entity_mut(tank).insert((Player, Armament::usual(map::Model::Tiger)));
        let start = Orbit { yaw: 0.6, pitch: 0.2, distance: 14.0 };
        let lens = Projection::from(PerspectiveProjection::default());
        let camera = app.world_mut().spawn((start, Follow::default(), Transform::default(), lens)).id();
        press(&mut app, CameraInput::default(), 60);
        (app, tank, camera)
    }

    /// Repite un pedido tantos cuadros.
    fn press(app: &mut App, input: CameraInput, frames: usize) {
        let CameraInput { look, sight, binoculars, zoom, recenter, .. } = input;
        for _ in 0..frames {
            app.insert_resource(CameraInput { look, sight, binoculars, zoom, recenter, ..default() });
            app.update();
        }
        app.insert_resource(CameraInput::default());
    }

    fn toggle() -> CameraInput {
        CameraInput { binoculars: Some(Raise::Toggle), ..default() }
    }

    fn view(app: &App, camera: Entity) -> Transform {
        *app.world().get::<Transform>(camera).unwrap()
    }

    fn fov(app: &App, camera: Entity) -> f32 {
        let Projection::Perspective(lens) = app.world().get::<Projection>(camera).unwrap() else { panic!() };
        lens.fov.to_degrees()
    }

    #[test]
    fn looking_around_leaves_the_gun_where_it_was() {
        let (mut app, tank, camera) = setup();
        let target = app.world().get::<Turret>(tank).unwrap().target.unwrap();
        press(&mut app, toggle(), 1);
        let looking = view(&app, camera);
        // Empieza mirando a lo que se apuntaba, desde arriba de la torreta.
        assert!(looking.forward().xz().angle_to((target - looking.translation).xz()).abs() < 0.01);
        assert!(looking.translation.distance(app.world().get::<Transform>(tank).unwrap().translation) < 4.0);
        press(&mut app, CameraInput { look: Vec2::new(0.05, 0.0), ..default() }, 90);
        let turned = view(&app, camera);
        assert!(turned.forward().angle_between(*looking.forward()) > 0.3);
        assert_eq!(app.world().get::<Turret>(tank).unwrap().target, Some(target));
        // Al bajarlos, la cámara y el cañón van a lo que se estaba mirando.
        press(&mut app, toggle(), 1);
        assert!(!app.world().resource::<Binoculars>().active && (fov(&app, camera) - 45.0).abs() < 0.01);
        press(&mut app, CameraInput::default(), 5);
        let aimed = aim_direction(&view(&app, camera));
        assert!(aimed.xz().angle_to(turned.forward().xz()).abs() < 0.03, "{aimed} {:?}", turned.forward());
    }

    #[test]
    fn the_zoom_stays_within_what_they_have_and_is_remembered() {
        let (mut app, _, camera) = setup();
        let spec = &TankSpec::tiger().binoculars;
        press(&mut app, toggle(), 1);
        let usual = fov(&app, camera);
        press(&mut app, CameraInput { zoom: 1, ..default() }, 60);
        press(&mut app, CameraInput::default(), 60);
        let zoom = app.world().resource::<Binoculars>().zoom;
        assert!((zoom - spec.zoom.1).abs() < 0.01, "{zoom}");
        assert!(fov(&app, camera) < 0.6 * usual);
        press(&mut app, toggle(), 1);
        assert!(!app.world().resource::<Binoculars>().active);
        press(&mut app, toggle(), 1);
        assert!((app.world().resource::<Binoculars>().zoom - spec.zoom.1).abs() < 0.01);
        press(&mut app, CameraInput { zoom: -1, ..default() }, 60);
        assert!((app.world().resource::<Binoculars>().wanted - spec.zoom.0).abs() < 0.01);
    }

    /// Apretar el stick derecho recorre los niveles y vuelve a empezar, también desde uno puesto con la rueda.
    #[test]
    fn pressing_the_stick_goes_through_the_zoom_levels() {
        let (mut app, _, _) = setup();
        press(&mut app, toggle(), 1);
        let click = |app: &mut App| {
            press(app, CameraInput { recenter: true, ..default() }, 1);
            app.world().resource::<Binoculars>().wanted
        };
        assert_eq!([(); 5].map(|()| click(&mut app)), [8.0, 12.0, 4.0, 6.0, 8.0]);
        press(&mut app, CameraInput { zoom: -1, ..default() }, 1);
        assert_eq!(click(&mut app), 8.0);
        let abrams = &TankSpec::m1a2().binoculars;
        assert_eq!([4.0, 7.0, 12.0, 20.0].map(|zoom| abrams.next_level(zoom)), [7.0, 12.0, 20.0, 4.0]);
    }

    /// De los binoculares a la mira: se bajan y el artillero lleva el cañón a lo que se miraba. Y al revés, también se puede.
    #[test]
    fn the_gunsight_takes_over_what_they_were_looking_at() {
        let (mut app, tank, camera) = setup();
        press(&mut app, toggle(), 1);
        press(&mut app, CameraInput { look: Vec2::new(0.05, 0.0), ..default() }, 60);
        let looking = view(&app, camera).forward();
        press(&mut app, CameraInput { sight: true, ..default() }, 1);
        assert!(app.world().resource::<Sight>().active && !app.world().resource::<Binoculars>().active);
        let place = view(&app, camera).translation;
        let toward = app.world().get::<Turret>(tank).unwrap().target.unwrap() - place;
        assert!(toward.xz().angle_to(looking.xz()).abs() < 0.05);
        press(&mut app, toggle(), 1);
        assert!(!app.world().resource::<Sight>().active && app.world().resource::<Binoculars>().active);
        assert!(app.world().get::<Armament>(tank).unwrap().sight.is_none());
    }

    #[test]
    fn the_reading_is_short() {
        assert_eq!(reading(6.0, None, Lang::Spanish), "6×");
        assert_eq!(reading(7.26, None, Lang::Spanish), "7,5×");
        assert_eq!(reading(7.26, Some(928.0), Lang::English), "7.5×     930 m");
    }
}
