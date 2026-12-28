//! Lo que se ve en el cielo por delante de la atmósfera: estrellas, luna y nubes, y la sombra de las nubes sobre el terreno.

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError},
    shader::ShaderRef,
};

use super::{Daylight, LightUp, cloud_noise};
use crate::graphics::Graphics;

/// Diámetro de la luna, en radianes: el doble del real. En pantalla, con el tamaño verdadero, parece mucho más chica que en el cielo.
const MOON_SIZE: f32 = 2.0 * 0.009;

pub struct DomePlugin;

impl Plugin for DomePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MaterialPlugin::<DomeMaterial>::default(), MaterialPlugin::<StarMaterial>::default()))
            .add_systems(Startup, hang)
            .add_systems(
                PreUpdate,
                paint.after(LightUp).run_if(resource_changed::<Daylight>.or_else(resource_changed::<Graphics>)),
            );
    }
}

/// Todo lo que `sky.wesl` necesita saber.
#[derive(ShaderType, Clone, Default)]
struct DomeLook {
    /// Hacia el sol; cuánto de noche es.
    sun: Vec4,
    /// Hacia la luna; diámetro, o 0 si no hay.
    moon: Vec4,
    /// Hacia dónde queda el norte de la luna; brillo.
    moon_north: Vec4,
    /// Hacia el astro que alumbra; pasos con los que se recorren las nubes.
    key: Vec4,
    /// Color de esa luz; parte que llega con el cielo cubierto.
    beam: Vec4,
    /// Luz del cielo; cuánto se cierra en una sola capa gris.
    ambient: Vec4,
    /// Parte del cielo cubierta; cuánto oscurece la sombra de una nube.
    clouds: Vec4,
    /// Polo norte y centro de la galaxia, para la Vía Láctea.
    galaxy_pole: Vec4,
    galaxy_heart: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct DomeMaterial {
    #[uniform(0)]
    look: DomeLook,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    noise: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    moon: Handle<Image>,
}

impl Material for DomeMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/sky.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/sky.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// Antes que todo lo transparente, pero después de las estrellas, así las nubes las tapan.
    fn depth_bias(&self) -> f32 {
        -1.0e6
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(ShaderType, Clone, Default)]
struct StarLook {
    /// Del catálogo al mundo.
    turn: Mat3,
    brightness: f32,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct StarMaterial {
    #[uniform(0)]
    look: StarLook,
}

impl Material for StarMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/stars.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/stars.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn depth_bias(&self) -> f32 {
        -2.0e6
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(2),
        ])?];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Estrella del catálogo.
struct Listed {
    place: Vec3,
    magnitude: f32,
    /// Índice B−V: negativo si es azul, más de 1 si es naranja.
    color: f32,
}

fn catalogue() -> Vec<Listed> {
    let text = include_str!("../../../../assets/data/stars.csv");
    let read = |line: &str| {
        let numbers: Vec<f32> = line.split(',').map_while(|part| part.trim().parse().ok()).collect();
        let [x, y, z, magnitude, color] = numbers[..] else { panic!("stars.csv: no se entiende «{line}»") };
        Listed { place: Vec3::new(x, y, z), magnitude, color }
    };
    text.lines().filter(|line| !line.starts_with('#') && !line.is_empty()).map(read).collect()
}

/// Color de una estrella según su temperatura, con la fórmula de Ballesteros, y el brillo repartido para que no cambie.
fn tint(color: f32) -> Vec3 {
    let kelvin = 4600.0 * (1.0 / (0.92 * color + 1.7) + 1.0 / (0.92 * color + 0.62));
    let warm = ((6600.0 - kelvin) / 3600.0).clamp(-1.0, 1.0);
    let rgb = if warm > 0.0 {
        Vec3::new(1.0, 1.0 - 0.32 * warm, 1.0 - 0.62 * warm)
    } else {
        Vec3::new(1.0 + 0.32 * warm, 1.0 + 0.16 * warm, 1.0)
    };
    rgb / rgb.element_sum() * 3.0
}

/// Un cuadradito por estrella. Los cuatro vértices están en el mismo lugar: los separa el shader, según el tamaño de la pantalla.
fn star_field() -> Mesh {
    let (mut places, mut corners, mut colors, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for star in catalogue() {
        let first = places.len() as u32;
        let rgb = tint(star.color);
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            places.push(star.place.to_array());
            corners.push(corner);
            colors.push([rgb.x, rgb.y, rgb.z, star.magnitude]);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices))
}

#[derive(Component)]
struct StarField;

fn hang(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut domes: ResMut<Assets<DomeMaterial>>,
    mut stars: ResMut<Assets<StarMaterial>>,
) {
    let look = (NoFrustumCulling, NotShadowCaster, NotShadowReceiver);
    let dome = DomeMaterial {
        look: DomeLook::default(),
        noise: images.add(cloud_noise::texture()),
        moon: assets.load("textures/sky/moon.png"),
    };
    let screen = meshes.add(Rectangle::new(2.0, 2.0));
    commands.spawn((Name::new("Nubes y luna"), Mesh3d(screen), MeshMaterial3d(domes.add(dome)), look.clone()));
    let field = stars.add(StarMaterial { look: StarLook::default() });
    commands.spawn((Name::new("Estrellas"), StarField, Mesh3d(meshes.add(star_field())), MeshMaterial3d(field), look));
}

fn paint(
    daylight: Res<Daylight>,
    graphics: Option<Res<Graphics>>,
    dome: Single<&MeshMaterial3d<DomeMaterial>>,
    field: Single<(&MeshMaterial3d<StarMaterial>, &mut Visibility), With<StarField>>,
    mut domes: ResMut<Assets<DomeMaterial>>,
    mut stars: ResMut<Assets<StarMaterial>>,
) {
    let turn = daylight.sky.celestial();
    let covered = daylight.sky.clouds / 100.0;
    if let Some(mut material) = domes.get_mut(&dome.0) {
        // Coordenadas de 1943, para que coincidan con el catálogo.
        let equatorial = |ra: f32, dec: f32| {
            let ((s, c), (ds, dc)) = (ra.to_radians().sin_cos(), dec.to_radians().sin_cos());
            turn * Vec3::new(dc * c, dc * s, ds)
        };
        let moon = daylight.moon.filter(|_| daylight.phase != map::Moon::New);
        // Lo que falta de luz directa es lo que se oscurece bajo una nube.
        let sunny = daylight.beam.element_sum() * daylight.key.y.max(0.0) * daylight.direct;
        let shade = 0.66 * sunny / (sunny + daylight.ambient.element_sum()).max(1e-6);
        material.look = DomeLook {
            sun: daylight.sun.extend(daylight.night),
            moon: moon.unwrap_or(Vec3::NEG_Y).extend(if moon.is_some() { MOON_SIZE } else { 0.0 }),
            moon_north: (turn * Vec3::Z).extend(0.16 + 1.1 * daylight.night),
            key: daylight.key.extend(graphics.map_or(32.0, |graphics| graphics.current().cloud_steps as f32)),
            beam: daylight.beam.extend(daylight.direct),
            ambient: daylight.ambient.extend(daylight.overcast),
            clouds: Vec4::new(covered, shade, 0.0, 0.0),
            galaxy_pole: equatorial(192.2, 27.4).extend(0.0),
            galaxy_heart: equatorial(265.5, -28.9).extend(0.0),
        };
    }
    let (material, mut visibility) = field.into_inner();
    let brightness = daylight.night.powi(3) * (1.0 - daylight.overcast);
    *visibility = if brightness > 0.001 { Visibility::Inherited } else { Visibility::Hidden };
    if let Some(mut material) = stars.get_mut(&material.0) {
        material.look = StarLook { turn, brightness };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_has_the_naked_eye_stars() {
        let stars = catalogue();
        assert!((9000..9200).contains(&stars.len()), "{}", stars.len());
        assert!(stars.iter().all(|star| (star.place.length() - 1.0).abs() < 1e-3 && (-1.5..8.0).contains(&star.magnitude)));
        assert!(stars[0].magnitude == -1.46, "la primera es Sirio");
        // La polar, a poco más de un grado del polo en 1943.
        let polaris = stars.iter().find(|star| star.place.z > 0.9997 && star.magnitude < 2.5).unwrap();
        assert!((0.9..1.1).contains(&polaris.place.z.acos().to_degrees()), "{}", polaris.place.z.acos().to_degrees());
    }

    #[test]
    fn hot_stars_are_blue_and_cool_ones_orange() {
        let (rigel, betelgeuse) = (tint(-0.03), tint(1.85));
        assert!(rigel.z > rigel.x && betelgeuse.x > 1.8 * betelgeuse.z, "{rigel} {betelgeuse}");
    }
}
