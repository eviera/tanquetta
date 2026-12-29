//! El final de un tanque: humo, incendio, munición que arde y explosión.

use std::collections::{HashMap, hash_map::Entry};

use armor::{Fate, Mount, Vent};
use avian3d::prelude::*;
use bevy::{prelude::*, world_serialization::WorldAssetRoot};

use super::{Damage, marks::Mark};
use map::noise;

use crate::{
    audio::{Clip, Sound},
    camera::{self, Orbit, Shake},
    particles::{Particle, Particles},
    tank::{TankModel, scene},
    vehicle::{Driver, Tank, Turret, spec::TankSpec, turret::gun_pose},
    weapons::{Dice, Trigger, effects::flash},
};

/// Segundos de humo antes de que la munición arda, y cuánto duran los chorros de fuego.
const SIMMER: f32 = 1.6;
const JETS: f32 = 6.0;
/// Lo que tarda la bola de fuego en tapar al tanque, para cambiarlo por la carcasa sin que se note.
const COVER: f32 = 0.14;
/// Segundos que tarda en apagarse casi todo el fuego.
const BURN_OUT: f32 = 55.0;

const FIRE: Vec3 = Vec3::new(7.0, 3.0, 0.65);
const BLACK_SMOKE: Vec3 = Vec3::new(0.088, 0.076, 0.068);
const GREY_SMOKE: Vec3 = Vec3::new(0.42, 0.37, 0.32);
const DUST: Vec3 = Vec3::new(0.95, 0.62, 0.32);

pub struct FatePlugin;

impl Plugin for FatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BurntPaint>().add_message::<Sound>().add_systems(
            Update,
            (fall_silent, smolder, perish, char, (burn_wrecks, topple).after(perish), fade_lights).after(camera::CameraSet),
        );
    }
}

/// Tanque fuera de combate.
#[derive(Component)]
pub struct Dying {
    fate: Fate,
    age: f32,
    /// Momento de la explosión, si va a explotar.
    blast: Option<f32>,
    /// Momento desde el que arde parejo.
    alight: f32,
    decided: bool,
}

impl Dying {
    pub fn new(fate: Fate) -> Self {
        let alight = if fate == Fate::CookOff { SIMMER + JETS } else { 0.0 };
        Self { fate, age: 0.0, blast: (fate == Fate::Explosion).then_some(0.0), alight, decided: false }
    }

    /// Fuerza de los chorros de pólvora encendida, de 0 a 1.
    pub fn jets(&self) -> f32 {
        let burning = self.age - SIMMER;
        let going =
            self.fate == Fate::CookOff && (0.0..JETS).contains(&burning) && self.blast.is_none_or(|blast| self.age < blast);
        if going { (burning / 0.5).min(1.0) * ((JETS - burning) / 1.6).clamp(0.25, 1.0) } else { 0.0 }
    }

    /// Fuerza del incendio, de 0 a 1.
    pub fn flames(&self) -> f32 {
        let since = self.age - self.alight;
        if self.fate == Fate::KnockedOut || since < 0.0 {
            return 0.0;
        }
        let grow = if self.fate == Fate::Burn { (0.25 + since / 6.0).min(1.0) } else { 1.0 };
        grow * (1.0 - since / BURN_OUT).max(0.0)
    }
}

/// Ya no hay quien maneje, apunte ni tire.
fn fall_silent(mut fallen: Query<(&mut Driver, &mut Turret, Option<&mut Trigger>), Added<Dying>>) {
    for (mut driver, mut turret, trigger) in &mut fallen {
        (*driver, turret.target) = (Driver::default(), None);
        if let Some(mut trigger) = trigger {
            *trigger = Trigger::default();
        }
    }
}

/// Cuántas partículas salen en este cuadro para una cantidad por segundo.
fn portion(rate: f32, dt: f32, dice: &mut Dice) -> usize {
    (rate * dt + dice.range(0.0, 1.0)) as usize
}

fn vent(vent: &Vent, spec: &TankSpec, turret: &Turret, place: &Transform) -> Vec3 {
    let at = Vec3::new(vent.at.0 as f32, vent.at.1 as f32, vent.at.2 as f32);
    match vent.mount {
        Mount::Hull => place.transform_point(at),
        Mount::Turret => place.transform_point(Vec3::from(spec.turret.pivot) + Quat::from_rotation_y(turret.yaw) * at),
    }
}

fn flame(particles: &mut Particles, dice: &mut Dice, at: Vec3, push: Vec3, size: f32) {
    let spread = 0.12 * push.length() + 0.4;
    particles.smoke.push(Particle {
        position: at + dice.ball() * 0.18 * size,
        velocity: push * dice.range(0.7, 1.15) + dice.ball() * spread,
        life: dice.range(0.45, 1.05),
        size: (0.28 * size, dice.range(0.75, 1.3) * size),
        color: BLACK_SMOKE * 1.4,
        alpha: 0.8,
        drag: 1.9,
        weight: -0.35,
        spin: dice.range(-3.1, 3.1),
        heat: dice.range(0.85, 1.1),
        ..default()
    });
}

fn smoke(particles: &mut Particles, dice: &mut Dice, at: Vec3, push: Vec3, size: f32, color: Vec3, alpha: f32) {
    particles.smoke.push(Particle {
        position: at + dice.ball() * 0.25 * size,
        velocity: push * dice.range(0.7, 1.2) + dice.ball() * 0.7,
        life: dice.range(6.0, 13.0),
        size: (0.35 * size, dice.range(2.2, 4.2) * size),
        color: color * dice.range(0.8, 1.3),
        alpha,
        drag: 0.55,
        weight: -0.11,
        spin: dice.range(-3.1, 3.1),
        ..default()
    });
}

/// El humo de un tanque dañado que sigue en combate: cuanto peor está, más humo.
fn smolder(
    time: Res<Time>,
    mut dice: Local<Dice>,
    mut particles: ResMut<Particles>,
    tanks: Query<(&Damage, &Tank, &Turret, &Transform), Without<Dying>>,
) {
    let (dt, dice) = (time.delta_secs(), &mut *dice);
    for (damage, Tank(spec), turret, place) in &tanks {
        let deck = vent(&damage.armor.deck, spec, turret, place);
        let hurt = (1.0 - damage.condition.integrity as f32 / 65.0).clamp(0.0, 1.0);
        if hurt > 0.0 {
            for _ in 0..portion(2.0 + 7.0 * hurt, dt, dice) {
                let color = GREY_SMOKE.lerp(BLACK_SMOKE, hurt);
                smoke(&mut particles, dice, deck, Vec3::Y * 1.6, 0.45 + 0.5 * hurt, color, 0.16 + 0.3 * hurt);
            }
        }
        // La munición que arde detrás de los paneles: el chorro sale para arriba y el tanque sigue andando.
        let venting = damage.condition.venting() as f32;
        for panel in damage.armor.panels.iter().filter(|_| venting > 0.0) {
            let (at, up) = (vent(panel, spec, turret, place), place.up().as_vec3());
            for _ in 0..portion(95.0, dt, dice) {
                flame(&mut particles, dice, at, up * (6.0 + 16.0 * venting), 0.5 + 0.9 * venting);
            }
            for _ in 0..portion(14.0, dt, dice) {
                smoke(&mut particles, dice, at + up * 4.0, up * 7.0, 1.1, BLACK_SMOKE, 0.6);
            }
            for _ in 0..portion(26.0, dt, dice) {
                ember(&mut particles, dice, at, up * dice_speed(6.0, 19.0, venting));
            }
        }
        if damage.condition.on_fire() {
            for _ in 0..portion(38.0, dt, dice) {
                let at = deck + place.rotation * Vec3::new(dice.range(-0.6, 0.6), 0.0, dice.range(-0.4, 0.6));
                flame(&mut particles, dice, at, Vec3::Y * 2.6, 0.75);
            }
            for _ in 0..portion(9.0, dt, dice) {
                smoke(&mut particles, dice, deck + Vec3::Y * 1.2, Vec3::Y * 3.0, 0.9, BLACK_SMOKE, 0.6);
            }
        }
    }
}

#[expect(clippy::too_many_arguments, clippy::type_complexity, reason = "sistema de Bevy")]
fn perish(
    mut commands: Commands,
    time: Res<Time>,
    mut dice: Local<Dice>,
    mut particles: ResMut<Particles>,
    mut shake: ResMut<Shake>,
    mut sounds: MessageWriter<Sound>,
    assets: Res<AssetServer>,
    camera: Single<&Transform, (With<Orbit>, Without<Dying>)>,
    mut lights: Query<&mut PointLight>,
    mut tanks: Query<(Entity, &mut Dying, &Damage, Option<&Tank>, &Turret, &mut Transform, &TankModel, Option<&BlazeLight>)>,
) {
    let (dt, dice) = (time.delta_secs(), &mut *dice);
    for (tank, mut dying, damage, spec, turret, mut place, model, blaze) in &mut tanks {
        if !dying.decided {
            dying.decided = true;
            // La mitad de las veces, después de los chorros de fuego termina de explotar.
            // Con paneles, el fuego tiene por dónde salir y no llega a explotar.
            if dying.fate == Fate::CookOff && damage.armor.panels.is_empty() && dice.range(0.0, 1.0) < 0.5 {
                dying.blast = Some(SIMMER + JETS * dice.range(0.75, 1.0));
            }
        }
        let before = dying.age;
        dying.age += dt;
        let age = dying.age;

        if let Some(moment) = dying.blast.filter(|&moment| before <= moment && moment < age) {
            dying.alight = moment;
            sounds.write(Sound::new(Clip::Explosion, place.translation + Vec3::Y));
            blast(&mut commands, &mut particles, dice, place.translation + Vec3::Y * 1.3);
            let distance = camera.translation.distance(place.translation);
            shake.0 = shake.0.max(0.45 * (1.0 - distance / 220.0).max(0.0));
        }
        if !model.wreck && dying.blast.is_some_and(|moment| age > moment + COVER) {
            let wreck = TankModel::wreck(model.model);
            place.translation.y -= wreck.sinkage();
            let mut tank = commands.entity(tank);
            tank.insert((wreck, RigidBody::Static)).remove::<(Tank, TransformInterpolation, Charring)>();
            if wreck.has_own_wreck() {
                tank.insert(WorldAssetRoot(scene(&assets, wreck)));
            }
        }
        let blown = model.wreck;

        // Por dónde sale el fuego: las escotillas y, cuando ya no quedan, el hueco de la torreta.
        let up = place.up().lerp(Vec3::Y, 0.5).normalize();
        let openings: Vec<Vec3> = match spec {
            Some(Tank(spec)) if !blown => {
                // La munición que está detrás de paneles sale por ahí, y no por las escotillas.
                let panels = dying.fate == Fate::CookOff && !damage.armor.panels.is_empty();
                let vents = if panels { &damage.armor.panels } else { &damage.armor.hatches };
                vents.iter().map(|opening| vent(opening, spec, turret, &place)).collect()
            }
            _ => {
                let deck = Vec3::new(damage.armor.deck.at.0 as f32, damage.armor.deck.at.1 as f32, damage.armor.deck.at.2 as f32);
                vec![place.transform_point(Vec3::Y * (deck.y + 0.15)), place.transform_point(deck - Vec3::Y * 0.2)]
            }
        };
        let deck = place.transform_point(Vec3::new(0.0, damage.armor.deck.at.1 as f32 - 0.05, 1.6));

        if dying.fate == Fate::KnockedOut {
            let strength = (1.0 - age / 40.0).clamp(0.15, 1.0);
            for _ in 0..portion(6.0 * strength, dt, dice) {
                smoke(&mut particles, dice, openings[0], up * 1.8, 0.6, GREY_SMOKE * 0.4, 0.35);
            }
            continue;
        }

        let cooking = dying.fate == Fate::CookOff && !blown && age < SIMMER + JETS;
        if cooking && age < SIMMER {
            // La presión empuja humo por todas las rendijas.
            let pressure = age / SIMMER;
            for &opening in &openings {
                for _ in 0..portion(10.0 + 22.0 * pressure, dt, dice) {
                    smoke(&mut particles, dice, opening, up * (2.0 + 6.0 * pressure), 0.5, GREY_SMOKE, 0.4);
                }
            }
        } else if cooking {
            // La pólvora arde a borbotones: el chorro sube y baja de intensidad.
            let burning = age - SIMMER;
            let swell = (burning / 0.5).min(1.0) * ((SIMMER + JETS - age) / 1.6).clamp(0.25, 1.0);
            for (i, &opening) in openings.iter().enumerate() {
                let pulse = 0.72 + 0.45 * noise::fbm(burning * 2.6, i as f32 * 9.0, 2, 3);
                // La escotilla del comandante es la salida más grande.
                let share = if i == 0 { 1.0 } else { 0.55 };
                let power = swell * pulse * share;
                for _ in 0..portion(95.0 * share, dt, dice) {
                    flame(&mut particles, dice, opening, up * (5.0 + 15.0 * power), 0.45 + 0.75 * power);
                }
                for _ in 0..portion(14.0 * share, dt, dice) {
                    smoke(&mut particles, dice, opening + up * (2.5 + 3.0 * power), up * 6.0, 1.0, BLACK_SMOKE, 0.6);
                }
                for _ in 0..portion(26.0 * share, dt, dice) {
                    ember(&mut particles, dice, opening, up * dice_speed(6.0, 19.0, power));
                }
            }
            // A veces el fuego encuentra salida por el cañón.
            if let Some(Tank(spec)) = spec
                && noise::fbm(burning * 1.1, 40.0, 2, 8) > -0.05
            {
                let gun = gun_pose(&spec.turret, turret, *place);
                let muzzle = gun.transform_point(Vec3::new(spec.turret.barrel.0, 0.0, -spec.turret.barrel.1));
                for _ in 0..portion(70.0, dt, dice) {
                    flame(&mut particles, dice, muzzle, gun.forward() * 10.0 * swell, 0.38);
                }
            }
            // Vainas que revientan.
            if dice.range(0.0, 1.0) < 3.0 * dt {
                let opening = openings[(dice.range(0.0, 1.0) * openings.len() as f32) as usize % openings.len()];
                particles.glow.push(flash(opening + up * 0.4, dice.range(0.8, 1.5), 0.08, FIRE * 3.0));
                for _ in 0..14 {
                    ember(&mut particles, dice, opening, up * 14.0);
                }
                shake.0 = shake.0.max(0.03);
                sounds.write(Sound::new(Clip::Pop, opening));
            }
        }

        // Incendio sostenido, que se va apagando.
        let since = age - dying.alight;
        if since > 0.0 {
            let grow = if dying.fate == Fate::Burn { (0.25 + since / 6.0).min(1.0) } else { 1.0 };
            let strength = dying.flames();
            for &source in openings.iter().take(2).chain([&deck]) {
                for _ in 0..portion(26.0 * strength, dt, dice) {
                    let at = source + place.rotation * Vec3::new(dice.range(-0.45, 0.45), -0.1, dice.range(-0.45, 0.45));
                    flame(&mut particles, dice, at, Vec3::Y * (1.6 + 2.6 * strength), 0.45 + 0.65 * strength);
                }
            }
            let smoky = grow * (1.0 - since / (BURN_OUT * 2.0)).max(0.12);
            for _ in 0..portion(19.0 * smoky * particles.density, dt, dice) {
                let source = if dice.range(0.0, 1.0) < 0.5 { deck } else { openings[0] };
                smoke(
                    &mut particles,
                    dice,
                    source + Vec3::Y * 1.1,
                    Vec3::Y * 3.4,
                    0.8 + 0.7 * smoky,
                    BLACK_SMOKE,
                    0.95 * smoky.max(0.45),
                );
            }
        }

        // La luz del fuego sobre la chapa y la arena.
        let glow = if cooking && age > SIMMER { 1.0 } else { (1.0 - since / BURN_OUT).clamp(0.0, 1.0) * 0.45 };
        let flicker = 0.75 + 0.5 * noise::fbm(age * 7.0, 3.0, 2, 13);
        match blaze.and_then(|blaze| lights.get_mut(blaze.0).ok()) {
            Some(mut light) => light.intensity = 2.6e6 * glow.max(0.0) * flicker * if since > 0.0 || cooking { 1.0 } else { 0.0 },
            None => {
                let light = commands
                    .spawn((
                        PointLight { color: Color::srgb(1.0, 0.72, 0.45), intensity: 0.0, range: 28.0, ..default() },
                        Transform::from_xyz(0.0, 3.4, 0.4),
                        ChildOf(tank),
                    ))
                    .id();
                commands.entity(tank).insert(BlazeLight(light));
            }
        }
    }
}

/// Luz que acompaña al incendio de un tanque.
#[derive(Component)]
struct BlazeLight(Entity);

fn dice_speed(from: f32, to: f32, power: f32) -> f32 {
    from + (to - from) * power
}

/// Chispa encendida que salta y cae.
fn ember(particles: &mut Particles, dice: &mut Dice, at: Vec3, push: Vec3) {
    particles.glow.push(Particle {
        position: at,
        velocity: push * dice.range(0.5, 1.2) + dice.ball() * push.length() * 0.35,
        life: dice.range(0.5, 1.7),
        size: (0.022, 0.008),
        color: Vec3::new(12.0, 5.0, 1.2),
        alpha: 1.0,
        drag: 0.8,
        weight: 1.0,
        streak: 0.028,
        ..default()
    });
}

/// Destello que ilumina los alrededores.
#[derive(Component)]
struct FlashLight(f32);

fn fade_lights(mut commands: Commands, time: Res<Time>, mut lights: Query<(Entity, &mut FlashLight, &mut PointLight)>) {
    for (entity, mut flash, mut light) in &mut lights {
        flash.0 += time.delta_secs();
        light.intensity *= (-time.delta_secs() * 7.0).exp();
        if flash.0 > 1.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Detona la munición: destello, bola de fuego, hongo de humo, polvo a ras del suelo y restos encendidos.
fn blast(commands: &mut Commands, particles: &mut Particles, dice: &mut Dice, at: Vec3) {
    commands.spawn((
        FlashLight(0.0),
        PointLight { color: Color::srgb(1.0, 0.72, 0.42), intensity: 7.0e7, range: 90.0, ..default() },
        Transform::from_translation(at + Vec3::Y * 2.5),
    ));
    particles.glow.push(flash(at + Vec3::Y, 9.0, 0.12, Vec3::new(14.0, 9.0, 4.5)));
    particles.glow.push(flash(at + Vec3::Y, 4.5, 0.22, Vec3::new(22.0, 13.0, 5.0)));
    for i in 0..70 {
        // Primero se abre hacia los costados y después sube.
        let lift = i as f32 / 70.0;
        let push = (dice.ball() * Vec3::new(1.0, 0.55, 1.0)).normalize_or(Vec3::Y) * dice.range(4.0, 15.0);
        particles.smoke.push(Particle {
            position: at + dice.ball() * 0.9,
            velocity: push * (1.0 - 0.5 * lift) + Vec3::Y * (3.0 + 13.0 * lift),
            life: dice.range(1.2, 2.8),
            size: (0.8, dice.range(1.8, 3.6)),
            color: BLACK_SMOKE * dice.range(1.0, 1.8),
            alpha: 0.9,
            drag: 2.4,
            weight: -0.28,
            spin: dice.range(-3.1, 3.1),
            heat: dice.range(0.95, 1.35),
            ..default()
        });
    }
    let clouds = (75.0 * particles.density) as u32;
    for i in 0..clouds {
        let lift = i as f32 / clouds as f32;
        particles.smoke.push(Particle {
            position: at + dice.ball() * 1.2,
            velocity: dice.ball() * 7.0 * (1.2 - lift) + Vec3::Y * (2.0 + 15.0 * lift),
            life: dice.range(6.0, 14.0),
            size: (0.9, dice.range(2.6, 5.2)),
            color: BLACK_SMOKE * dice.range(0.8, 1.9),
            alpha: 0.78,
            drag: 1.25,
            weight: -0.09,
            spin: dice.range(-3.1, 3.1),
            ..default()
        });
    }
    let ground = at - Vec3::Y * 1.0;
    let ring = (56.0 * particles.density) as u32;
    for i in 0..ring {
        let around = Quat::from_rotation_y(i as f32 / ring as f32 * std::f32::consts::TAU) * Vec3::X;
        particles.smoke.push(Particle {
            position: ground + around * 1.6 + Vec3::Y * dice.range(0.0, 0.4),
            velocity: around * dice.range(9.0, 21.0) + Vec3::Y * dice.range(0.3, 2.6),
            life: dice.range(2.6, 6.5),
            size: (0.6, dice.range(1.8, 3.4)),
            color: DUST * dice.range(0.8, 1.05),
            alpha: 0.5,
            drag: 2.6,
            weight: -0.01,
            spin: dice.range(-3.1, 3.1),
            ..default()
        });
    }
    for _ in 0..90 {
        let push = (dice.ball() + Vec3::Y * 0.6).normalize_or(Vec3::Y) * dice.range(12.0, 34.0);
        ember(particles, dice, at, push);
    }
    // Pedazos de chapa.
    for _ in 0..46 {
        particles.smoke.push(Particle {
            position: at,
            velocity: (dice.ball() + Vec3::Y * 0.7).normalize_or(Vec3::Y) * dice.range(8.0, 27.0),
            life: dice.range(1.6, 3.4),
            size: (dice.range(0.04, 0.15), 0.04),
            color: Vec3::new(0.035, 0.03, 0.026),
            alpha: 1.0,
            drag: 0.25,
            weight: 1.0,
            streak: 0.012,
            solid: true,
            ..default()
        });
    }
}

/// Copias propias de los materiales de un tanque, para ennegrecerlo sin tocar a los demás.
#[derive(Component)]
struct Charring(Vec<Handle<StandardMaterial>>);

/// El fuego quema la pintura de a poco.
fn char(
    mut commands: Commands,
    tanks: Query<(Entity, &Dying, Option<&Charring>), With<Tank>>,
    children: Query<&Children>,
    mut parts: Query<&mut MeshMaterial3d<StandardMaterial>, Without<Mark>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (tank, dying, charring) in &tanks {
        if dying.fate == Fate::KnockedOut {
            continue;
        }
        let Some(charring) = charring else {
            let mut copies: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>> = HashMap::new();
            for entity in children.iter_descendants(tank) {
                let Ok(mut part) = parts.get_mut(entity) else { continue };
                let id = part.0.id();
                let copy = match copies.entry(id) {
                    Entry::Occupied(copy) => copy.into_mut(),
                    Entry::Vacant(slot) => {
                        let Some(original) = materials.get(id).cloned() else { continue };
                        slot.insert(materials.add(original))
                    }
                };
                part.0 = copy.clone();
            }
            commands.entity(tank).insert(Charring(copies.into_values().collect()));
            continue;
        };
        let start = if dying.fate == Fate::CookOff { SIMMER } else { 1.0 };
        let burnt = ((dying.age - start) / 14.0).clamp(0.0, 1.0);
        // Alcanza con cambiarlo de a pasos: cada cambio vuelve a subir el material a la placa de video.
        let step = |age: f32| (((age - start) / 14.0).clamp(0.0, 1.0) * 40.0) as u32;
        if step(dying.age) == step(dying.age - 1.0 / 30.0) {
            continue;
        }
        for handle in &charring.0 {
            if let Some(mut material) = materials.get_mut(handle) {
                scorch(&mut material, burnt);
            }
        }
    }
}

/// Pintura quemada: `burnt` va de 0, sana, a 1, hollín y chapa.
fn scorch(material: &mut StandardMaterial, burnt: f32) {
    let shade = 1.0 - 0.86 * burnt;
    material.base_color = Color::linear_rgb(shade, shade * (1.0 - 0.06 * burnt), shade * (1.0 - 0.1 * burnt));
    material.perceptual_roughness = 1.0;
    material.metallic = 1.0 - burnt;
    material.reflectance = 0.5 - 0.35 * burnt;
}

/// Versión quemada de cada material, para las carcasas que usan el modelo del tanque sano.
#[derive(Resource, Default)]
struct BurntPaint(HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>);

/// Pieza que ya está quemada.
#[derive(Component)]
struct Scorched;

/// Las carcasas sin modelo propio son el mismo tanque, negro. Vale para el que acaba de explotar y para el que ya estaba así en el mapa,
/// cuyas piezas aparecen de a poco.
fn burn_wrecks(
    mut commands: Commands,
    wrecks: Query<(Entity, &TankModel)>,
    children: Query<&Children>,
    mut parts: Query<&mut MeshMaterial3d<StandardMaterial>, (Without<Mark>, Without<Scorched>)>,
    mut paint: ResMut<BurntPaint>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (wreck, model) in &wrecks {
        if !model.wreck || model.has_own_wreck() {
            continue;
        }
        for entity in children.iter_descendants(wreck) {
            let Ok(mut part) = parts.get_mut(entity) else { continue };
            let id = part.0.id();
            let burnt = match paint.0.entry(id) {
                Entry::Occupied(burnt) => burnt.into_mut(),
                Entry::Vacant(slot) => {
                    let Some(mut material) = materials.get(id).cloned() else { continue };
                    scorch(&mut material, 1.0);
                    slot.insert(materials.add(material))
                }
            };
            part.0 = burnt.clone();
            commands.entity(entity).insert(Scorched);
        }
    }
}

/// La torreta de una carcasa ya está fuera de lugar.
#[derive(Component)]
struct Toppled;

/// A las mismas carcasas, la explosión les saca la torreta de su anillo y les tumba el cañón. ESTIMADO, para que se note de lejos.
fn topple(
    mut commands: Commands,
    wrecks: Query<(Entity, &TankModel), Without<Toppled>>,
    children: Query<&Children>,
    mut parts: Query<(&Name, &mut Transform)>,
) {
    for (wreck, model) in &wrecks {
        if !model.wreck || model.has_own_wreck() {
            continue;
        }
        for entity in children.iter_descendants(wreck) {
            let Ok((name, mut place)) = parts.get_mut(entity) else { continue };
            match name.as_str() {
                "Turret" => {
                    place.translation += Vec3::new(0.24, 0.10, 0.16);
                    place.rotation *= Quat::from_euler(EulerRot::YXZ, 0.35, 0.10, -0.17);
                    commands.entity(wreck).insert(Toppled);
                }
                "Gun" => place.rotation = Quat::from_rotation_x(-0.12),
                _ => {}
            }
        }
    }
}
