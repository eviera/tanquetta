//! La antena: gira de un lado al otro mirando hacia adelante del casco, y recibe lo que rebota.
//!
//! Cada pulso sale en una dirección. Primero recorre el perfil del terreno: rebota más donde el suelo da de frente a la antena, y lo
//! que queda detrás de una loma o de una casa no devuelve nada. Después busca lo que haya dentro del haz: rocas (todo lo que lleve
//! `Reflector`) y tanques. A diferencia de la vista, atraviesa las plantas.
//!
//! La pantalla es de fósforo: lo dibujado queda fijo en el vidrio, no en el terreno, y se apaga solo. Hasta que el haz vuelve a pasar
//! nada se corrige. Por eso, al doblar, cada contacto deja atrás su eco anterior, más débil. El radar no sabe de quién es un tanque,
//! ni si es una carcasa.

use std::f32::consts::{PI, TAU};

use avian3d::prelude::*;
use bevy::prelude::*;
use map::noise;

use super::{Instruments, Reach, bearing};
use crate::{
    ai::{Lines, eyes, landmarks},
    controls::Player,
    damage::Dying,
    tank::TankModel,
    terrain::Terrain,
    town::Masonry,
    vehicle::Tank,
    world::Restart,
};

/// Lo que devuelve el eco, además del suelo y de los tanques.
#[derive(Component)]
pub struct Reflector;

/// Direcciones en las que se guarda el eco, una por grado de una punta a la otra del sector, y casilleros de distancia en cada una.
pub const BEAMS: usize = 181;
pub const CELLS: usize = 160;
/// Hasta dónde gira para cada lado, y segundos que tarda en ir de una punta a la otra. ESTIMADO.
pub const SECTOR: f32 = PI / 2.0;
const SWEEP: f32 = 2.0;
/// Pulsos en cada barrido.
const PULSES: f32 = 180.0;
/// Mitad del ancho del haz. Lo que esté adentro devuelve eco, por eso de lejos todo se ve más ancho. ESTIMADO.
const HALF_BEAM: f32 = 1.3 * PI / 180.0;
/// Eco de una pared, y metros que ocupa en la pantalla. ESTIMADO.
const WALL: f32 = 0.85;
const THICK: f32 = 4.0;
/// Metros del mástil, por encima de la escotilla.
const MAST: f32 = 1.0;
/// Segundos que tarda en apagarse el eco en la pantalla. El haz vuelve a pasar a los 2 s por el medio y a los 4 por las puntas. ESTIMADO.
const PERSISTENCE: f32 = 3.0;
/// Lo que tarda el haz, de sobra, en pasar por encima de un tanque.
const PASS: f32 = 0.3;

pub struct RadarPlugin;

impl Plugin for RadarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Radar>().add_systems(
            Update,
            (
                // Al cambiar de alcance, lo dibujado queda en otra escala.
                (|mut radar: ResMut<Radar>| *radar = Radar::default()).run_if(
                    |mut restarts: MessageReader<Restart>, reach: Res<Reach>| restarts.read().count() > 0 || reach.is_changed(),
                ),
                scan.run_if(|instruments: Res<Instruments>| instruments.radar).run_if(resource_exists::<Terrain>),
            )
                .chain(),
        );
    }
}

/// El eco de un tanque en una pasada del haz.
#[derive(Clone, Copy, Debug)]
pub struct Blip {
    pub id: u32,
    tank: Entity,
    /// Dónde quedó dibujado: derecha y arriba, en partes del alcance.
    pub spot: Vec2,
    age: f32,
}

impl Blip {
    pub fn glow(&self) -> f32 {
        glow(self.age)
    }
}

/// Brillo de lo que se dibujó hace `age` segundos, de 0 a 1. Empieza a bajar apenas pasa el haz.
fn glow(age: f32) -> f32 {
    (1.0 - age / PERSISTENCE).clamp(0.0, 1.0).powf(1.6)
}

#[derive(Resource)]
pub struct Radar {
    /// Barridos hechos: en los pares va hacia la derecha y en los impares vuelve.
    turns: f32,
    /// Pulsos emitidos, para que el ruido no se repita.
    pulses: i32,
    /// Rumbo del último pulso.
    last: Option<f32>,
    /// Hacia dónde apunta la antena respecto del casco, en radianes.
    pub offset: f32,
    /// Lo que devolvió cada casillero, de 0 a 1, por dirección.
    echo: Vec<f32>,
    /// Segundos desde que el haz pasó por cada dirección.
    age: Vec<f32>,
    pub blips: Vec<Blip>,
    /// Marcas hechas hasta ahora, para numerarlas.
    marks: u32,
    /// Todavía hay quien la use.
    pub working: bool,
}

impl Default for Radar {
    fn default() -> Self {
        Self {
            turns: 0.5,
            pulses: 0,
            last: None,
            offset: 0.0,
            echo: vec![0.0; BEAMS * CELLS],
            age: vec![PERSISTENCE; BEAMS],
            blips: Vec::new(),
            marks: 0,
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
            let glow = glow(*age);
            beam.iter().map(move |echo| (echo * glow * 255.0) as u8)
        })
    }

    /// Si un tanque está a la vista en la pantalla.
    pub fn shows(&self, tank: Entity) -> bool {
        self.blips.iter().any(|blip| blip.tank == tank)
    }

    fn fade(&mut self, dt: f32) {
        self.age.iter_mut().for_each(|age| *age = (*age + dt).min(PERSISTENCE));
        self.blips.iter_mut().for_each(|blip| blip.age += dt);
        self.blips.retain(|blip| blip.age < PERSISTENCE);
    }

    /// Un contacto. Mientras el haz le pasa por encima es una sola marca; en la pasada siguiente deja otra, y la vieja se apaga donde
    /// estaba.
    fn mark(&mut self, tank: Entity, spot: Vec2) {
        if let Some(blip) = self.blips.iter_mut().find(|blip| blip.tank == tank && blip.age < PASS) {
            (blip.spot, blip.age) = (spot, 0.0);
            return;
        }
        self.marks += 1;
        self.blips.push(Blip { id: self.marks, tank, spot, age: 0.0 });
    }

    #[cfg(test)]
    fn strongest(&self, offset: f32, distances: std::ops::Range<f32>, range: f32) -> f32 {
        let cell = range / CELLS as f32;
        let cells = (distances.start / cell) as usize..(distances.end / cell) as usize;
        self.echo[row(offset) * CELLS..][cells].iter().copied().fold(0.0, f32::max)
    }
}

/// Renglón en el que se guarda una dirección, medida desde el frente del casco.
fn row(offset: f32) -> usize {
    ((offset + SECTOR).to_degrees().round() as usize).min(BEAMS - 1)
}

/// Lugar en la pantalla de algo que está en esa dirección: derecha y arriba, en partes del alcance.
fn spot(way: Vec3, heading: f32, range: f32) -> Vec2 {
    let (sin, cos) = (bearing(way) - heading).sin_cos();
    Vec2::new(sin, cos.max(0.0)) * way.xz().length() / range
}

/// Cuánto hay que girar para pasar de un rumbo a otro, por el lado más corto.
fn turn(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// Lo que devuelven el suelo y las paredes en una dirección, y lo más alto que tapan hasta cada casillero, como pendiente desde la
/// antena. De cada pared hacen falta su distancia y la altura de su borde de arriba, de la más cercana a la más lejana.
fn profile(ground: impl Fn(f32) -> f32, walls: &[(f32, f32)], height: f32, range: f32) -> ([f32; CELLS], [f32; CELLS]) {
    // Cada cuántos metros se mide el suelo.
    let stride = range / CELLS as f32 / 2.0;
    let mut walls = walls.iter().peekable();
    let mut wall_ends = 0.0;
    let (mut echo, mut skyline) = ([0.0; CELLS], [f32::NEG_INFINITY; CELLS]);
    let mut top = f32::NEG_INFINITY;
    let mut before = ground(0.0);
    for step in 1..CELLS * 2 {
        let distance = step as f32 * stride;
        let here = ground(distance);
        let climb = (here - before) / stride;
        before = here;
        let look = (here - height) / distance;
        let cell = step / 2;
        while let Some((_, roof)) = walls.next_if(|wall| wall.0 <= distance) {
            // Solo devuelve lo que asoma por encima de lo que hay adelante.
            let edge = (roof - height) / distance;
            if edge > top {
                top = edge;
                wall_ends = distance + THICK;
            }
        }
        // Con menos pendiente que algo más cercano, está en la sombra.
        if look >= top {
            top = look;
            // Ángulo entre el haz y el suelo: de refilón casi todo el pulso sigue de largo.
            let facing = (climb.atan() - look.atan()).max(0.0);
            echo[cell] = f32::max(echo[cell], (facing / 0.5).min(1.0).powf(0.8));
        }
        if distance < wall_ends {
            echo[cell] = WALL;
        }
        skyline[cell] = top;
    }
    skyline[0] = skyline[0].max(skyline[1]);
    (echo, skyline)
}

type Target<'a> = (Entity, &'a Transform, Option<&'a Tank>);

#[expect(clippy::too_many_arguments, clippy::type_complexity, reason = "sistema de Bevy")]
fn scan(
    time: Res<Time>,
    terrain: Res<Terrain>,
    lines: Lines,
    mut radar: ResMut<Radar>,
    reach: Res<Reach>,
    player: Query<(Entity, &Tank, &Transform), (With<Player>, Without<Dying>)>,
    targets: Query<Target, (Without<Player>, Or<(With<Tank>, With<TankModel>)>)>,
    solids: Query<&ColliderAabb, (With<Reflector>, Without<Masonry>)>,
) {
    let range = reach.0;
    let cell_of = |distance: f32| ((distance / range * CELLS as f32) as usize).min(CELLS - 1);
    let radar = &mut *radar;
    radar.fade(time.delta_secs());
    let own = player.single();
    radar.working = own.is_ok();
    let Ok((own, Tank(spec), place)) = own else { return };
    let heading = bearing(*place.forward());
    let antenna = eyes(spec, *place) + Vec3::Y * MAST;

    let after = radar.turns + time.delta_secs().min(0.25) / SWEEP;
    let due = (after * PULSES) as i32 - (radar.turns * PULSES) as i32;
    for pulse in 1..=due {
        radar.turns = ((after * PULSES) as i32 - due + pulse) as f32 / PULSES;
        radar.pulses += 1;
        let part = 1.0 - (radar.turns.rem_euclid(2.0) - 1.0).abs();
        radar.offset = (2.0 * part - 1.0) * SECTOR;
        let azimuth = heading + radar.offset;
        let ahead = Vec2::new(azimuth.sin(), -azimuth.cos());

        let ground = |distance: f32| terrain.height(antenna.x + ahead.x * distance, antenna.z + ahead.y * distance);
        let mut walls: Vec<_> = terrain
            .town()
            .into_iter()
            .flat_map(|town| town.solids())
            .filter(|(plan, _)| plan.at.distance_squared(antenna.xz()) < (range + 30.0) * (range + 30.0))
            .filter_map(|(plan, tall)| Some((plan.hit(antenna.xz(), ahead, range)?, terrain.height(plan.at.x, plan.at.y) + tall)))
            .collect();
        walls.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut echo, skyline) = profile(ground, &walls, antenna.y, range);
        // El eco del suelo nunca es parejo.
        for (cell, echo) in echo.iter_mut().enumerate() {
            let noise = noise::hash(radar.pulses, cell as i32, 71);
            // Una pared devuelve parejo.
            *echo *= if *echo == WALL { 0.8 + 0.2 * noise } else { 0.35 + 0.65 * noise };
        }
        let from = radar.last.replace(azimuth).unwrap_or(azimuth);
        // Lo que quedó entre este pulso y el anterior también cuenta.
        let gap = turn(from, azimuth).abs() / 2.0;
        let inside = |way: Vec2, half: f32| {
            let distance = way.length();
            (1.0..range).contains(&distance)
                && turn(azimuth, bearing(way.extend(0.0).xzy())).abs() < HALF_BEAM + gap + (half / distance).atan()
        };

        for solid in &solids {
            let (center, half) = ((solid.min + solid.max) / 2.0, (solid.max - solid.min) / 2.0);
            let way = (center - antenna).xz();
            if inside(way, half.xz().max_element()) {
                let distance = way.length();
                let cell = cell_of(distance);
                // Tiene que asomar por encima de lo que hay adelante.
                if (solid.max.y - antenna.y) / distance > skyline[cell.saturating_sub(1)] {
                    let size = (half.y * half.xz().max_element()).sqrt();
                    echo[cell] = f32::max(echo[cell], (0.25 + 0.35 * size).min(1.0));
                }
            }
        }
        for (tank, at, body) in &targets {
            let way = (at.translation - antenna).xz();
            if !inside(way, 1.5) {
                continue;
            }
            let points = match body {
                Some(Tank(spec)) => landmarks(spec).to_vec(),
                None => vec![Vec3::Y * 1.2, Vec3::Y * 2.0],
            };
            if points.iter().any(|&point| lines.free(antenna, at.transform_point(point), [own, tank])) {
                echo[cell_of(way.length())] = 1.0;
                radar.mark(tank, spot(at.translation - antenna, heading, range));
            }
        }
        let row = row(radar.offset);
        radar.echo[row * CELLS..][..CELLS].copy_from_slice(&echo);
        radar.age[row] = 0.0;
    }
    radar.turns = after;
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use bevy::time::TimeUpdateStrategy;
    use map::{Land, Map, Model};

    use super::{super::RANGE, *};
    const CELL: f32 = RANGE / CELLS as f32;
    const TOWN: f32 = super::super::TOWN_RANGE;
    use crate::{
        physics::{GroundPlugin, PhysicsCorePlugin, TICK_RATE, ground_layers},
        vehicle::{VehiclePlugin, spawn_body, spec::TankSpec},
        world::Scenario,
    };

    /// El suelo parejo devuelve poco; una loma, mucho del lado que da a la antena, y atrás deja una sombra.
    #[test]
    fn a_hill_shines_in_front_and_hides_what_is_behind() {
        let hill = |distance: f32| 12.0 * (-((distance - 300.0) / 40.0).powi(2)).exp();
        let (echo, skyline) = profile(hill, &[], 3.0, RANGE);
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
                .init_resource::<Reach>()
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
            tank
        }

        fn run(&mut self, seconds: f64) {
            (0..(seconds * TICK_RATE) as u32).for_each(|_| self.app.update());
        }

        fn marks(&self, tank: Entity) -> Vec<Blip> {
            self.app.world().resource::<Radar>().blips.iter().filter(|blip| blip.tank == tank).copied().collect()
        }

        /// El eco más nuevo de un tanque.
        fn sees(&self, tank: Entity) -> Option<Blip> {
            self.marks(tank).into_iter().min_by(|a, b| a.age.total_cmp(&b.age))
        }
    }

    /// Encuentra lo que tiene adelante, no lo de atrás ni lo que está más lejos. Arriba va lo que está adelante del casco.
    #[test]
    fn it_finds_what_is_ahead() {
        let mut bench = Bench::new();
        let ahead = bench.tank(Model::Sherman, 20.0, -90.0);
        let aside = bench.tank(Model::Abrams, -70.0, -30.0);
        let behind = bench.tank(Model::Sherman, 0.0, 90.0);
        let far = bench.tank(Model::Sherman, 0.0, -900.0);
        bench.run(2.9);
        for (tank, x, y) in [(ahead, 20.0, 90.0), (aside, -70.0, 30.0)] {
            let spot = bench.sees(tank).unwrap().spot * RANGE;
            assert!(spot.distance(Vec2::new(x, y)) < 3.0, "{spot}");
        }
        assert!(bench.sees(behind).is_none() && bench.sees(far).is_none());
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
        assert_eq!(bench.app.world().resource::<Radar>().strongest(0.0, 50.0..70.0, RANGE), 1.0);
        bench.app.world_mut().despawn(wall);
        bench.run(2.5);
        assert!(bench.sees(hidden).is_some());
        // Sin nadie que la use, la antena se detiene y todo se borra.
        let own = bench.app.world_mut().query_filtered::<Entity, With<Player>>().single(bench.app.world()).unwrap();
        bench.app.world_mut().entity_mut(own).remove::<Player>();
        bench.run(PERSISTENCE as f64 + 0.2);
        let radar = bench.app.world().resource::<Radar>();
        assert!(!radar.working && radar.blips.is_empty() && radar.picture().all(|pixel| pixel == 0));
    }

    /// Las casas devuelven el pulso y tapan lo que tienen atrás; por la calle, el haz pasa.
    #[test]
    fn houses_hide_a_tank_and_streets_do_not() {
        let land = Land {
            ranges: Vec::new(),
            djebels: Vec::new(),
            summits: Vec::new(),
            town: Some(map::Town::default()),
            ..Map::demo().land
        };
        let terrain = Terrain::new(&land);
        let town = terrain.town().unwrap();
        let house = town.buildings.iter().find(|house| house.footprint().half.min_element() > 4.0).unwrap();
        let plan = house.footprint();
        // Mirando a la casa desde la vereda de enfrente, el tanque está justo atrás.
        let (from, way) = (plan.at + house.front * (plan.radius() + 8.0), -house.front);
        let walls: Vec<_> = town.solids().filter_map(|(plan, tall)| Some((plan.hit(from, way, TOWN)?, tall))).collect();
        let first = walls.iter().map(|wall| wall.0).fold(f32::MAX, f32::min);
        assert!(first < plan.radius() + 8.0, "el haz no encontró la casa");
        let mut walls = walls;
        walls.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (echo, skyline) = profile(|_| 0.0, &walls, 3.0, TOWN);
        let cell = (first / TOWN * CELLS as f32) as usize;
        assert!(echo[cell..cell + 2].contains(&WALL));
        // Detrás de la pared no vuelve nada del suelo, y un tanque de 3 m no asoma.
        assert!(echo[cell + 2..].iter().all(|&echo| echo == 0.0 || echo == WALL));
        assert!(skyline[cell + 4] > 0.0);
        // Sin paredes, el suelo parejo sí devuelve algo.
        assert!(profile(|_| 0.0, &[], 3.0, TOWN).0[cell + 4] > 0.0);
    }

    /// Al doblar, el eco viejo queda donde estaba en la pantalla, y se ve más débil que el nuevo.
    #[test]
    fn turning_leaves_a_fainter_echo_behind() {
        let mut bench = Bench::new();
        let tank = bench.tank(Model::Sherman, 0.0, -90.0);
        while bench.sees(tank).is_none_or(|blip| blip.age < 0.4) {
            bench.run(0.02);
        }
        let first = bench.sees(tank).unwrap();
        // El casco gira 30° a la derecha: el contacto pasa a estar 30° a la izquierda.
        let own = bench.app.world_mut().query_filtered::<Entity, With<Player>>().single(bench.app.world()).unwrap();
        bench.app.world_mut().get_mut::<Rotation>(own).unwrap().0 = Quat::from_rotation_y(-PI / 6.0);
        bench.run(0.2);
        assert_eq!(bench.sees(tank).unwrap().spot, first.spot, "el haz todavía no volvió");
        while bench.marks(tank).len() < 2 {
            bench.run(0.02);
            assert!(bench.sees(tank).is_some(), "se apagó antes de que volviera el haz");
        }
        let marks = bench.marks(tank);
        assert_eq!((marks[0].id, marks[0].spot), (first.id, first.spot));
        let turned = marks[1].spot.x.atan2(marks[1].spot.y).to_degrees();
        assert!((turned + 30.0).abs() < 3.0, "{turned}°");
        assert!(marks[0].glow() > 0.02 && marks[0].glow() < 0.5 * marks[1].glow());
    }

    /// Quieto, cada pasada dibuja encima de la anterior.
    #[test]
    fn a_still_contact_stays_in_one_place() {
        let mut bench = Bench::new();
        let tank = bench.tank(Model::Sherman, 0.0, -90.0);
        bench.run(6.5);
        let marks = bench.marks(tank);
        assert!((1..=2).contains(&marks.len()), "{}", marks.len());
        assert!(marks.iter().all(|mark| mark.spot.distance(marks[0].spot) * RANGE < 1.0));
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
        // Al terminar una ida, por todas las direcciones pasó hace 2 s o menos.
        while bench.app.world().resource::<Radar>().way() < 0.0 {
            bench.app.update();
        }
        while bench.app.world().resource::<Radar>().way() > 0.0 {
            bench.app.update();
        }
        let ages = &bench.app.world().resource::<Radar>().age;
        assert!(ages.iter().all(|&age| age < SWEEP + 0.05), "quedaron direcciones sin barrer");
    }
}
