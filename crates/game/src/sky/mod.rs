//! El cielo de la partida: sol o luna, estrellas y nubes, según la hora y el tiempo que pide el mapa.
//!
//! La hora no avanza durante la partida. Las posiciones de los astros las calcula `map::sky`; acá se decide cuánta luz dan.
//!
//! De día a noche la luz baja unas cien mil veces y el ojo se acostumbra. En vez de cambiar la exposición de la cámara se aumenta la luz
//! del cielo cuando es poca: así el fuego, los fogonazos y las trazadoras se siguen viendo como lo que son, y de noche alumbran.

mod cloud_noise;
mod dome;

use bevy::{
    light::{SunDisk, light_consts::lux},
    pbr::{DistanceFog, FogFalloff},
    prelude::*,
};
use map::{Moon, Sky, sky::bearing, smoothstep};

use crate::{camera::Orbit, weapons::Dice, world::Scenario};

/// Luminancia, en cd/m², que en pantalla queda como 1. Sale de la exposición de la cámara (`world.rs`).
const WHITE: f32 = 1.2 * 10_809.0;

/// Decide la luz de cada mapa. Lo que dependa de `Daylight` va después.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LightUp;

/// La luz de esta partida. Los colores son lo que devolvería una superficie blanca, en la escala de la pantalla.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Daylight {
    pub sky: Sky,
    /// La que salió, si era al azar.
    pub phase: Moon,
    /// Hacia el sol y hacia la luna.
    pub sun: Vec3,
    pub moon: Option<Vec3>,
    /// Hacia el astro que hace las sombras.
    pub key: Vec3,
    /// Lo que alumbra ese astro después de cruzar el aire, sin contar las nubes.
    pub beam: Vec3,
    /// Parte de esa luz que dejan pasar las nubes cuando tapan todo.
    pub direct: f32,
    /// Lo que alumbra el cielo, nubes incluidas. De noche es menos que lo que se suma a los tanques y al suelo para poder jugar:
    /// sin luna, las nubes y el humo son manchas oscuras.
    pub ambient: Vec3,
    /// Cuánto de noche es, de 0 a 1.
    pub night: f32,
    /// Cuánto se cierra el cielo hasta ser una sola capa gris, de 0 a 1.
    pub overcast: f32,
    sun_lux: f32,
    moon_lux: f32,
}

/// Busca un valor entre puntos (x, y) ordenados. Interpola por proporción: la luz cambia muchas veces de tamaño.
fn between(points: &[(f32, f32)], x: f32) -> f32 {
    let after = points.partition_point(|point| point.0 < x);
    match (after.checked_sub(1).map(|i| points[i]), points.get(after)) {
        (Some((x0, y0)), Some(&(x1, y1))) => y0 * (y1 / y0).powf((x - x0) / (x1 - x0)),
        (Some((_, y)), None) | (None, Some(&(_, y))) => y,
        (None, None) => 1.0,
    }
}

/// Lo que queda de la luz de un astro después de cruzar la atmósfera: de tarde se pone naranja. Dispersión de Rayleigh y polvo, con los
/// mismos valores que la atmósfera de Bevy, y la masa de aire de Kasten y Young.
fn through_air(height: f32) -> Vec3 {
    let h = height.max(-1.0);
    let air = 1.0 / (h.to_radians().sin() + 0.505_72 * (h + 6.079_95).powf(-1.6364));
    (Vec3::new(0.0464, 0.1085, 0.2648) + 0.005).map(|depth| (-depth * air).exp())
}

/// Cuánto se aumenta la luz del sol según su altura, porque el ojo se acostumbra a que haya menos. `ESTIMADO`, mirando el resultado.
const SUN_GAIN: [(f32, f32); 7] = [(-8.0, 60.0), (-4.0, 26.0), (-1.0, 7.0), (2.0, 3.0), (6.0, 1.9), (14.0, 1.25), (25.0, 1.0)];
/// Luz de un cielo cubierto, en la escala de la pantalla, según la altura del sol. `ESTIMADO`
const GREY: [(f32, f32); 7] = [(-12.0, 0.015), (-8.0, 0.065), (-5.0, 0.15), (0.0, 0.34), (6.0, 0.54), (18.0, 0.84), (40.0, 1.05)];
/// Color de la luz de la luna.
const MOON_TINT: Vec3 = Vec3::new(0.50, 0.76, 1.25);
/// Luz de la luna llena respecto de la del sol. La de verdad es unas 400.000 veces menor. `ESTIMADO`
const MOONLIGHT: f32 = 0.14;
/// Lo que alumbran las estrellas y el propio aire en una noche sin luna: lo justo para distinguir un tanque. `ESTIMADO`
const STARLIGHT: Vec3 = Vec3::new(0.320, 0.450, 0.690);

impl Daylight {
    pub fn new(sky: Sky, dice: u32) -> Self {
        let phase = sky.moon.drawn(dice);
        let (sun, moon) = (sky.sun(), sky.moon(phase));
        let sun_height = bearing(sun).0;
        let moon_height = moon.map_or(-90.0, |moon| bearing(moon).0);
        let night = 1.0 - smoothstep(-11.0, -1.0, sun_height);
        let covered = sky.clouds / 100.0;
        let overcast = smoothstep(0.72, 1.0, covered);
        // Con el cielo cubierto no hay sombras, pero queda una pizca de luz con dirección.
        let direct = 1.0 - 0.97 * smoothstep(0.62, 0.98, covered);

        let sun_lux = lux::RAW_SUNLIGHT * between(&SUN_GAIN, sun_height) * smoothstep(-12.0, -6.0, sun_height);
        let moon_lux = lux::RAW_SUNLIGHT * MOONLIGHT * phase.glow() * night * smoothstep(-1.0, 7.0, moon_height);
        let by_moon = sun_height < -1.0 && moon_lux > 0.0;
        let white = |lux: f32| lux / std::f32::consts::PI / WHITE;
        let (key, beam) = match moon {
            Some(moon) if by_moon => (moon, through_air(moon_height) * MOON_TINT * white(moon_lux)),
            _ => (sun, through_air(sun_height) * white(sun_lux) * smoothstep(-2.5, 0.5, sun_height)),
        };
        // Al atardecer el gris se pone azulado.
        let grey = Vec3::new(0.93, 0.97, 1.03).lerp(Vec3::new(0.62, 0.78, 1.12), 1.0 - smoothstep(-4.0, 9.0, sun_height));
        let grey =
            grey * between(&GREY, sun_height) + STARLIGHT * night * 0.14 + Vec3::new(0.7, 0.85, 1.1) * white(moon_lux) * 0.55;
        // Lo que devuelve un cielo despejado, a ojo: solo lo usan las nubes y el humo.
        let blue = Vec3::new(0.30, 0.37, 0.48) * between(&GREY, sun_height) + STARLIGHT * night * 0.14 + beam * night * 0.3;
        let ambient = blue.lerp(grey, smoothstep(0.45, 0.95, covered));
        Self {
            sky,
            phase,
            sun,
            moon,
            key,
            beam,
            direct,
            ambient,
            night,
            overcast,
            sun_lux: sun_lux * direct,
            moon_lux: moon_lux * direct,
        }
    }

    /// Luz pareja que se suma a la que calcula la atmósfera, que no sabe de nubes ni de estrellas.
    fn fill(&self) -> Vec3 {
        // Con el sol muy bajo, además, la atmósfera da menos luz de la que se ve en el cielo.
        let low = 1.0 - smoothstep(0.0, 14.0, bearing(self.sun).0);
        STARLIGHT * self.night + 1.3 * self.ambient * (1.0 - self.direct).max(0.45 * low * (1.0 - self.night))
    }

    /// Color del cielo cubierto cerca del horizonte.
    fn haze(&self) -> Vec3 {
        self.ambient * 0.85
    }
}

impl Default for Daylight {
    fn default() -> Self {
        Self::new(Sky::default(), 0)
    }
}

/// El sol o la luna.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum Star {
    Sun,
    Moon,
}

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Daylight>()
            .insert_resource(GlobalAmbientLight::NONE)
            .add_plugins(dome::DomePlugin)
            .add_systems(PreUpdate, (choose, light_up).chain().in_set(LightUp).run_if(resource_changed::<Scenario>));
    }
}

/// Las dos luces. Van siempre las dos; la que no corresponde queda apagada.
pub fn lights() -> [impl Bundle; 2] {
    [(Star::Sun, "Sol"), (Star::Moon, "Luna")].map(|(star, name)| {
        let light = DirectionalLight { contact_shadows_enabled: true, ..default() };
        // El disco de la luna lo dibuja `dome`, con su fase.
        (Name::new(name), star, light, if star == Star::Sun { SunDisk::EARTH } else { SunDisk::OFF })
    })
}

fn choose(mut commands: Commands, scenario: Res<Scenario>, dice: Option<Res<Dice>>) {
    // No se gasta un tiro del azar de la partida: solo se mira.
    let dice = dice.map_or(0, |dice| (Dice(dice.0 ^ 0x4C55_4E41).roll() * 5.0) as u32);
    let daylight = Daylight::new(scenario.0.sky, dice);
    let ((height, heading), hour) = (bearing(daylight.sun), scenario.0.sky.hour);
    info!("hora {hour:.2}: sol a {height:.0}° al {heading:.0}°, luna {:?}", daylight.phase);
    commands.insert_resource(daylight);
}

fn light_up(
    mut commands: Commands,
    daylight: Res<Daylight>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut stars: Query<(&Star, &mut DirectionalLight, &mut Transform)>,
    camera: Query<Entity, With<Orbit>>,
) {
    for (star, mut light, mut place) in &mut stars {
        let (toward, lux) = match star {
            Star::Sun => (daylight.sun, daylight.sun_lux),
            Star::Moon => (daylight.moon.unwrap_or(Vec3::NEG_Y), daylight.moon_lux),
        };
        light.illuminance = lux;
        // Más azul que la de verdad: es como se ve de noche.
        // Y el sol, con menos rojo cuando está bajo: el ojo también se acostumbra al color.
        let used_to = 1.0 - smoothstep(0.0, 12.0, bearing(daylight.sun).0);
        let sunlight = Vec3::ONE.lerp(Vec3::new(0.82, 1.20, 1.55), used_to);
        let tint = if *star == Star::Sun { sunlight } else { MOON_TINT };
        light.color = Color::linear_rgb(tint.x, tint.y, tint.z);
        light.shadow_maps_enabled = lux > 0.0 && toward == daylight.key && toward.y > 0.0;
        *place = Transform::from_translation(toward).looking_at(Vec3::ZERO, Vec3::Y);
    }
    let fill = daylight.fill();
    let level = fill.max_element();
    *ambient = GlobalAmbientLight {
        color: if level > 0.0 { Color::linear_rgb(fill.x / level, fill.y / level, fill.z / level) } else { Color::BLACK },
        brightness: level * WHITE,
        ..default()
    };
    let Ok(camera) = camera.single() else { return };
    // La bruma de un día nublado. Con cielo despejado alcanza con la de la atmósfera.
    let (haze, thick) = (daylight.haze(), smoothstep(0.35, 1.0, daylight.sky.clouds / 100.0));
    if thick > 0.0 {
        commands.entity(camera).insert(DistanceFog {
            color: Color::linear_rgb(haze.x, haze.y, haze.z),
            falloff: FogFalloff::Exponential { density: thick * 1.7e-4 },
            ..default()
        });
    } else {
        commands.entity(camera).remove::<DistanceFog>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(hour: f32, clouds: f32, moon: Moon) -> Daylight {
        Daylight::new(Sky { hour, clouds, moon, ..default() }, 0)
    }

    fn level(light: &Daylight) -> f32 {
        light.beam.element_sum() * light.key.y.max(0.0) * light.direct + light.ambient.element_sum()
    }

    #[test]
    fn it_gets_dark_little_by_little_but_never_black() {
        let levels: Vec<f32> = (0..=22).map(|i| level(&light(13.0 + i as f32 * 0.35, 0.0, Moon::None))).collect();
        assert!(levels.windows(2).all(|pair| pair[1] <= pair[0] * 1.02), "{levels:?}");
        assert!(levels.windows(2).all(|pair| pair[1] > pair[0] * 0.3), "cambia de golpe: {levels:?}");
        assert!(*levels.last().unwrap() > 0.02, "{levels:?}");
    }

    #[test]
    fn the_moon_takes_over_at_night() {
        let night = light(0.6, 0.0, Moon::Full);
        assert_eq!(Some(night.key), night.moon);
        assert!(level(&night) > 1.5 * level(&light(0.6, 0.0, Moon::None)));
        assert!(night.sun_lux == 0.0 && night.night == 1.0);
        let day = light(12.0, 0.0, Moon::Full);
        assert!(day.key == day.sun && day.moon_lux == 0.0 && day.night == 0.0);
    }

    #[test]
    fn clouds_take_the_shadows_away() {
        let direct: Vec<f32> = [0.0, 40.0, 75.0, 100.0].map(|clouds| light(12.0, clouds, Moon::None).direct).into();
        assert!(direct[0] == 1.0 && direct[1] == 1.0 && direct[2] < 1.0 && direct[3] < 0.1, "{direct:?}");
        assert!(light(12.0, 100.0, Moon::None).overcast == 1.0);
    }

    #[test]
    fn the_low_sun_is_orange() {
        let (high, low) = (through_air(50.0), through_air(3.0));
        assert!(high.z / high.x > 0.7 && low.z / low.x < 0.15, "{high} {low}");
    }
}
