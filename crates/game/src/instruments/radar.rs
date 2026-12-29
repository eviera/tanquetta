//! La antena: gira de un lado al otro mirando hacia adelante del casco, y recibe lo que rebota.
//!
//! Cada pulso sale en una dirección. Primero recorre el perfil del terreno: rebota más donde el suelo da de frente a la antena, y lo
//! que queda detrás de una loma no devuelve nada. Después busca lo sólido que haya dentro del haz: rocas, tanques y, cuando existan,
//! casas (todo lo que lleve `Reflector`). A diferencia de la vista, atraviesa las plantas.
//!
//! Nada se actualiza hasta que el haz vuelve a pasar: un tanque que se mueve sigue dibujado donde estaba.

use std::f32::consts::{PI, TAU};

use avian3d::prelude::*;
use bevy::prelude::*;
use map::noise;

use super::{Instruments, RANGE, bearing};
use crate::{
    ai::{Lines, Lookout, eyes, landmarks},
    controls::Player,
    damage::{Damage, Dying},
    tank::TankModel,
    terrain::Terrain,
    vehicle::Tank,
    world::Restart,
};

/// Lo que devuelve el eco además del suelo y de los tanques.
#[derive(Component)]
pub struct Reflector;

/// Direcciones en las que se guarda el eco, en toda la vuelta, y casilleros de distancia en cada una.
pub const BEAMS: usize = 360;
pub const CELLS: usize = 160;
const CELL: f32 = RANGE / CELLS as f32;
/// Cada cuántos metros se mide el suelo.
const STRIDE: f32 = CELL / 2.0;
/// Hasta dónde gira para cada lado, y segundos que tarda en ir de una punta a la otra. ESTIMADO.
pub const SECTOR: f32 = PI / 2.0;
const SWEEP: f32 = 2.0;
/// Pulsos en cada barrido.
const PULSES: f32 = 180.0;
/// Mitad del ancho del haz. Lo que esté adentro devuelve eco, por eso de lejos todo se ve más ancho. ESTIMADO.
const HALF_BEAM: f32 = 1.3 * PI / 180.0;
/// Metros del mástil, por encima de la escotilla.
const MAST: f32 = 1.0;
/// Segundos que tarda en apagarse el eco en la pantalla. En las puntas el haz vuelve cada 4 s.
pub const PERSISTENCE: f32 = 4.2;

pub struct RadarPlugin;

impl Plugin for RadarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Radar>().add_systems(
            Update,
            (
                (|mut radar: ResMut<Radar>| *radar = Radar::default()).run_if(on_message::<Restart>),
                scan.run_if(|instruments: Res<Instruments>| instruments.radar).run_if(resource_exists::<Terrain>),
            )
                .chain(),
        );
    }
}

/// Un tanque identificado. Las carcasas no llevan marca: son un eco más, como las rocas.
#[derive(Clone, Copy, Debug)]
pub struct Blip {
    pub tank: Entity,
    /// Dónde estaba cuando pasó el haz.
    pub at: Vec3,
    pub age: f32,
    /// Enemigo o amigo.
    pub hostile: bool,
}

#[derive(Resource)]
pub struct Radar {
    /// Barridos hechos: en los pares va hacia la derecha y en los impares vuelve.
    turns: f32,
    /// Pulsos emitidos, para que el ruido no se repita.
    pulses: i32,
    /// Rumbo del último pulso.
    last: Option<f32>,
    /// Rumbo del casco y hacia dónde apunta la antena respecto de él, en radianes.
    pub heading: f32,
    pub offset: f32,
    /// Lo que devolvió cada casillero, de 0 a 1, por dirección.
    echo: Vec<f32>,
    /// Segundos desde que el haz pasó por cada dirección.
    age: Vec<f32>,
    pub blips: Vec<Blip>,
    /// Todavía hay quien la use.
    pub working: bool,
}

impl Default for Radar {
    fn default() -> Self {
        Self {
            turns: 0.5,
            pulses: 0,
            last: None,
            heading: 0.0,
            offset: 0.0,
            echo: vec![0.0; BEAMS * CELLS],
            age: vec![PERSISTENCE; BEAMS],
            blips: Vec::new(),
            working: true,
        }
    }
}

impl Radar {
    /// 1 si la antena va hacia la derecha, −1 si vuelve.
    pub fn way(&self) -> f32 {
        if self.turns.rem_euclid(2.0) < 1.0 { 1.0 } else { -1.0 }
    }

    /// Brillo de cada casillero en este momento, de 0 a 255: una fila por dirección.
    pub fn picture(&self) -> impl Iterator<Item = u8> {
        self.echo.chunks(CELLS).zip(&self.age).flat_map(|(beam, age)| {
            let glow = (1.0 - age / PERSISTENCE).clamp(0.0, 1.0).powf(1.3);
            beam.iter().map(move |echo| (echo * glow * 255.0) as u8)
        })
    }

    fn fade(&mut self, dt: f32) {
        self.age.iter_mut().for_each(|age| *age = (*age + dt).min(PERSISTENCE));
        self.blips.iter_mut().for_each(|blip| blip.age += dt);
        self.blips.retain(|blip| blip.age < PERSISTENCE);
    }

    /// Guarda lo que devolvió un pulso en todas las direcciones por las que pasó desde el anterior. Si el tanque dobla mientras la
    /// antena gira, son varias.
    fn paint(&mut self, from: f32, to: f32, cells: &[f32; CELLS]) {
        let degrees = turn(from, to).to_degrees();
        let steps = degrees.abs().ceil().clamp(1.0, 20.0);
        for step in 1..=steps as usize {
            let beam = (from.to_degrees() + degrees * step as f32 / steps).round().rem_euclid(BEAMS as f32) as usize % BEAMS;
            self.echo[beam * CELLS..][..CELLS].copy_from_slice(cells);
            self.age[beam] = 0.0;
        }
    }

    #[cfg(test)]
    fn strongest(&self, bearing: f32, distances: std::ops::Range<f32>) -> f32 {
        let beam = bearing.to_degrees().round().rem_euclid(BEAMS as f32) as usize;
        let cells = (distances.start / CELL) as usize..(distances.end / CELL) as usize;
        self.echo[beam * CELLS..][cells].iter().copied().fold(0.0, f32::max)
    }
}

/// Cuánto hay que girar para pasar de un rumbo a otro, por el lado más corto.
fn turn(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// Lo que devuelve el suelo en una dirección, y lo más alto que tapa el terreno hasta cada casillero, como pendiente desde la antena.
fn profile(ground: impl Fn(f32) -> f32, height: f32) -> ([f32; CELLS], [f32; CELLS]) {
    let (mut echo, mut skyline) = ([0.0; CELLS], [f32::NEG_INFINITY; CELLS]);
    let mut top = f32::NEG_INFINITY;
    let mut before = ground(0.0);
    for step in 1..CELLS * 2 {
        let distance = step as f32 * STRIDE;
        let here = ground(distance);
        let climb = (here - before) / STRIDE;
        before = here;
        let look = (here - height) / distance;
        let cell = step / 2;
        // Con menos pendiente que algo más cercano, está en la sombra.
        if look >= top {
            top = look;
            // Ángulo entre el haz y el suelo: de refilón casi todo el pulso sigue de largo.
            let facing = (climb.atan() - look.atan()).max(0.0);
            echo[cell] = f32::max(echo[cell], (facing / 0.5).min(1.0).powf(0.8));
        }
        skyline[cell] = top;
    }
    skyline[0] = skyline[0].max(skyline[1]);
    (echo, skyline)
}

type Target<'a> = (Entity, &'a Transform, Option<&'a Tank>, Option<&'a TankModel>, Has<Lookout>, Has<Damage>, Has<Dying>);

#[expect(clippy::type_complexity, reason = "sistema de Bevy")]
fn scan(
    time: Res<Time>,
    terrain: Res<Terrain>,
    lines: Lines,
    mut radar: ResMut<Radar>,
    player: Query<(Entity, &Tank, &Transform), (With<Player>, Without<Dying>)>,
    targets: Query<Target, (Without<Player>, Or<(With<Tank>, With<TankModel>)>)>,
    solids: Query<&ColliderAabb, With<Reflector>>,
) {
    let radar = &mut *radar;
    radar.fade(time.delta_secs());
    let own = player.single();
    radar.working = own.is_ok();
    let Ok((own, Tank(spec), place)) = own else { return };
    radar.heading = bearing(*place.forward());
    let antenna = eyes(spec, *place) + Vec3::Y * MAST;

    let after = radar.turns + time.delta_secs().min(0.25) / SWEEP;
    let due = (after * PULSES) as i32 - (radar.turns * PULSES) as i32;
    for pulse in 1..=due {
        radar.turns = ((after * PULSES) as i32 - due + pulse) as f32 / PULSES;
        radar.pulses += 1;
        let part = 1.0 - (radar.turns.rem_euclid(2.0) - 1.0).abs();
        radar.offset = (2.0 * part - 1.0) * SECTOR;
        let azimuth = radar.heading + radar.offset;
        let ahead = Vec2::new(azimuth.sin(), -azimuth.cos());

        let ground = |distance: f32| terrain.height(antenna.x + ahead.x * distance, antenna.z + ahead.y * distance);
        let (mut echo, skyline) = profile(ground, antenna.y);
        // El eco del suelo nunca es parejo.
        for (cell, echo) in echo.iter_mut().enumerate() {
            *echo *= 0.35 + 0.65 * noise::hash(radar.pulses, cell as i32, 71);
        }
        let from = radar.last.replace(azimuth).unwrap_or(azimuth);
        // Lo que quedó entre este pulso y el anterior también cuenta.
        let gap = turn(from, azimuth).abs() / 2.0;
        let inside = |way: Vec2, half: f32| {
            let distance = way.length();
            (1.0..RANGE).contains(&distance)
                && turn(azimuth, bearing(way.extend(0.0).xzy())).abs() < HALF_BEAM + gap + (half / distance).atan()
        };

        for solid in &solids {
            let (center, half) = ((solid.min + solid.max) / 2.0, (solid.max - solid.min) / 2.0);
            let way = (center - antenna).xz();
            if inside(way, half.xz().max_element()) {
                let distance = way.length();
                let cell = (distance / CELL) as usize;
                // Tiene que asomar por encima de lo que hay adelante.
                if (solid.max.y - antenna.y) / distance > skyline[cell.saturating_sub(1)] {
                    let size = (half.y * half.xz().max_element()).sqrt();
                    echo[cell] = f32::max(echo[cell], (0.25 + 0.35 * size).min(1.0));
                }
            }
        }
        for (tank, at, body, model, hostile, sound, dying) in &targets {
            let way = (at.translation - antenna).xz();
            if !inside(way, 1.5) {
                continue;
            }
            let points = match body {
                Some(Tank(spec)) => landmarks(spec).to_vec(),
                None => vec![Vec3::Y * 1.2, Vec3::Y * 2.0],
            };
            if points.iter().any(|&point| lines.free(antenna, at.transform_point(point), [own, tank])) {
                echo[(way.length() / CELL) as usize] = 1.0;
                let wreck = dying || !sound || model.is_some_and(|model| model.wreck);
                radar.blips.retain(|blip| blip.tank != tank);
                if !wreck {
                    radar.blips.push(Blip { tank, at: at.translation, age: 0.0, hostile });
                }
            }
        }
        radar.paint(from, azimuth, &echo);
    }
    radar.turns = after;
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use armor::Armor;
    use bevy::time::TimeUpdateStrategy;
    use map::{Land, Map, Model, Skill};

    use super::*;
    use crate::{
        physics::{GroundPlugin, PhysicsCorePlugin, TICK_RATE, ground_layers},
        vehicle::{VehiclePlugin, spawn_body, spec::TankSpec},
        world::Scenario,
    };

    /// El suelo parejo devuelve poco; una loma, mucho del lado que da a la antena, y atrás deja una sombra.
    #[test]
    fn a_hill_shines_in_front_and_hides_what_is_behind() {
        let hill = |distance: f32| 12.0 * (-((distance - 300.0) / 40.0).powi(2)).exp();
        let (echo, skyline) = profile(hill, 3.0);
        let most = |from: f32, to: f32| echo[(from / CELL) as usize..(to / CELL) as usize].iter().copied().fold(0.0, f32::max);
        assert!(most(100.0, 200.0) < 0.15, "llano: {}", most(100.0, 200.0));
        assert!(most(250.0, 300.0) > 0.4, "ladera: {}", most(250.0, 300.0));
        assert_eq!(most(320.0, 790.0), 0.0, "atrás de la loma");
        // Un tanque de 3 m a 400 m queda tapado, y una torre de 20 m asoma.
        let cell = (400.0 / CELL) as usize;
        assert!(0.0 < skyline[cell] && 17.0 / 400.0 > skyline[cell]);
    }

    struct Bench {
        app: App,
    }

    impl Bench {
        fn new() -> Self {
            let mut app = App::new();
            // Un mapa sin cerros.
            let land = Land { ranges: Vec::new(), djebels: Vec::new(), summits: Vec::new(), ..Map::demo().land };
            app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin))
                .add_plugins((PhysicsCorePlugin, GroundPlugin, VehiclePlugin, RadarPlugin))
                .insert_resource(Terrain::new(&land))
                .insert_resource(Scenario(Map::demo()))
                .insert_resource(Instruments::new(None))
                .add_message::<Restart>()
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / TICK_RATE)));
            app.finish();
            app.cleanup();
            app.update();
            let mut bench = Self { app };
            let own = bench.tank(Model::PanzerII, 0.0, 0.0);
            bench.app.world_mut().entity_mut(own).insert(Player);
            bench
        }

        fn tank(&mut self, model: Model, x: f32, z: f32) -> Entity {
            let place = self.app.world().resource::<Terrain>().resting_transform(x, z, 0.0, 1.8);
            let tank = spawn_body(&mut self.app.world_mut().commands(), Arc::new(TankSpec::of(model)), place, 0.0);
            self.app.world_mut().flush();
            self.app.world_mut().entity_mut(tank).insert(Damage::new(Arc::new(Armor::sherman())));
            tank
        }

        fn run(&mut self, seconds: f64) {
            (0..(seconds * TICK_RATE) as u32).for_each(|_| self.app.update());
        }

        fn sees(&self, tank: Entity) -> Option<Blip> {
            self.app.world().resource::<Radar>().blips.iter().find(|blip| blip.tank == tank).copied()
        }
    }

    /// Encuentra lo que tiene adelante, no lo de atrás ni lo que está más lejos, y distingue a los enemigos.
    #[test]
    fn it_finds_and_identifies_what_is_ahead() {
        let mut bench = Bench::new();
        let ahead = bench.tank(Model::Sherman, 20.0, -90.0);
        let aside = bench.tank(Model::Abrams, -70.0, -30.0);
        let behind = bench.tank(Model::Sherman, 0.0, 90.0);
        let far = bench.tank(Model::Sherman, 0.0, -900.0);
        bench.app.world_mut().entity_mut(ahead).insert(Lookout::new(Skill::Rookie.crew()));
        bench.run(4.0);
        assert!(bench.sees(ahead).unwrap().hostile);
        assert!(!bench.sees(aside).unwrap().hostile);
        assert!(bench.sees(behind).is_none() && bench.sees(far).is_none());
        // Destruido, sigue devolviendo eco, pero ya no lleva marca.
        bench.app.world_mut().entity_mut(ahead).remove::<Damage>();
        bench.run(4.0);
        assert!(bench.sees(ahead).is_none());
        let bearing = bearing(Vec3::new(20.0, 0.0, -90.0));
        assert_eq!(bench.app.world().resource::<Radar>().strongest(bearing, 80.0..105.0), 1.0);
    }

    /// Una pared devuelve el pulso y esconde lo que tiene atrás. El eco viejo se apaga solo.
    #[test]
    fn a_wall_echoes_and_casts_a_shadow() {
        let mut bench = Bench::new();
        let hidden = bench.tank(Model::Sherman, 0.0, -100.0);
        let height = bench.app.world().resource::<Terrain>().height(0.0, -60.0);
        let wall = (RigidBody::Static, Collider::cuboid(30.0, 8.0, 2.0), Transform::from_xyz(0.0, height + 3.0, -60.0));
        let wall = bench.app.world_mut().spawn((wall, ground_layers(), Reflector)).id();
        bench.run(2.5);
        assert!(bench.sees(hidden).is_none());
        assert_eq!(bench.app.world().resource::<Radar>().strongest(0.0, 50.0..70.0), 1.0);
        bench.app.world_mut().despawn(wall);
        bench.run(4.0);
        assert!(bench.sees(hidden).is_some());
        // Sin nadie que la use, la antena se detiene y todo se borra.
        let own = bench.app.world_mut().query_filtered::<Entity, With<Player>>().single(bench.app.world()).unwrap();
        bench.app.world_mut().entity_mut(own).remove::<Player>();
        bench.run(PERSISTENCE as f64 + 0.2);
        let radar = bench.app.world().resource::<Radar>();
        assert!(!radar.working && radar.blips.is_empty() && radar.picture().all(|pixel| pixel == 0));
    }

    /// Lo que se movió sigue dibujado donde estaba hasta que el haz vuelve a pasar.
    #[test]
    fn echoes_stay_where_the_beam_left_them() {
        let mut bench = Bench::new();
        let tank = bench.tank(Model::Sherman, 0.0, -90.0);
        bench.run(2.0);
        let first = bench.sees(tank).unwrap();
        // Con la antena yéndose para un costado, el tanque se corre.
        while bench.sees(tank).unwrap().age < 0.3 {
            bench.run(0.02);
        }
        bench.app.world_mut().get_mut::<Position>(tank).unwrap().0.x = 30.0;
        bench.run(0.2);
        assert!((bench.sees(tank).unwrap().at.x - first.at.x).abs() < 0.5);
        bench.run(2.5);
        assert!((bench.sees(tank).unwrap().at.x - 30.0).abs() < 2.0);
    }

    /// La antena va y viene, sin salirse del sector ni saltear direcciones.
    #[test]
    fn the_antenna_sweeps_back_and_forth() {
        let mut bench = Bench::new();
        let (mut least, mut most) = (0.0f32, 0.0f32);
        for _ in 0..500 {
            bench.app.update();
            let radar = bench.app.world().resource::<Radar>();
            (least, most) = (least.min(radar.offset), most.max(radar.offset));
        }
        assert!((least + SECTOR).abs() < 0.03 && (most - SECTOR).abs() < 0.03, "de {least} a {most}");
        let radar = bench.app.world().resource::<Radar>();
        let heading = radar.heading.to_degrees().round() as i32;
        for degrees in -88..=88 {
            assert!(radar.age[(heading + degrees).rem_euclid(360) as usize] < PERSISTENCE, "quedó sin barrer {degrees}°");
        }
    }
}
