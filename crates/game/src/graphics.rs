//! Niveles gráficos: medio, alto y ultra. Se cambian con la tecla G y el elegido se recuerda para la próxima.

use std::path::PathBuf;

use bevy::{
    anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening,
    camera::{ImageRenderTarget, RenderTarget},
    core_pipeline::tonemapping::Tonemapping,
    input::InputSystems,
    light::DirectionalLightShadowMap,
    pbr::{ContactShadows, ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel},
    prelude::*,
    render::render_resource::TextureFormat,
    window::{PrimaryWindow, WindowRef},
};
use serde::Deserialize;

use crate::{
    camera::{CameraSet, Orbit},
    menu::playing,
    particles::Particles,
};

/// Nivel con el que se juega por primera vez.
const DEFAULT: &str = "alto";
/// Segundos que se ve el cartel al cambiar.
const NOTICE: f32 = 3.0;

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
struct Profile {
    name: String,
    hint: String,
    render_scale: f32,
    sharpening: f32,
    shadow_map: usize,
    ambient_occlusion: Occlusion,
    contact_shadows: bool,
    particles: f32,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
enum Occlusion {
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

impl Occlusion {
    fn level(self) -> Option<ScreenSpaceAmbientOcclusionQualityLevel> {
        use ScreenSpaceAmbientOcclusionQualityLevel as Level;
        match self {
            Self::Off => None,
            Self::Low => Some(Level::Low),
            Self::Medium => Some(Level::Medium),
            Self::High => Some(Level::High),
            Self::Ultra => Some(Level::Ultra),
        }
    }
}

#[derive(Resource)]
struct Graphics {
    profiles: Vec<Profile>,
    chosen: usize,
    /// Dónde se recuerda la elección. Las capturas no la leen ni la guardan.
    file: Option<PathBuf>,
}

impl Graphics {
    fn new(forced: Option<String>, file: Option<PathBuf>) -> Self {
        let profiles = profiles();
        let wanted = forced.or_else(|| std::fs::read_to_string(file.as_ref()?).ok()).unwrap_or_default();
        let find = |name: &str| profiles.iter().position(|profile| profile.name == name);
        let chosen = find(wanted.trim()).or_else(|| find(DEFAULT)).unwrap_or_default();
        Self { profiles, chosen, file }
    }

    fn current(&self) -> &Profile {
        &self.profiles[self.chosen]
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let saved =
            file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, &self.current().name));
        if let Err(error) = saved {
            warn!("no se pudo recordar el nivel gráfico en {}: {error}", file.display());
        }
    }
}

fn profiles() -> Vec<Profile> {
    ron::from_str(include_str!("../../../assets/data/graphics.ron")).unwrap_or_else(|error| panic!("graphics.ron: {error}"))
}

/// Carpeta de preferencias de cada sistema.
fn settings_file() -> Option<PathBuf> {
    let folder = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA")?.into()
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".config")
    };
    Some(folder.join("Tanquetta/graficos.txt"))
}

pub struct GraphicsPlugin {
    /// Nivel pedido por la línea de comandos.
    pub forced: Option<String>,
    pub remember: bool,
}

/// Lee la tecla y aplica el nivel.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ApplyGraphics;

impl Plugin for GraphicsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Graphics::new(self.forced.clone(), self.remember.then(settings_file).flatten()))
            .add_systems(Startup, setup)
            // Antes de que la cámara y los indicadores pregunten el tamaño de la pantalla.
            .add_systems(
                PreUpdate,
                (choose.run_if(playing), apply.run_if(resource_changed::<Graphics>), fit_canvas)
                    .chain()
                    .in_set(ApplyGraphics)
                    .after(InputSystems),
            )
            .add_systems(Update, fade_notice.after(CameraSet));
    }
}

/// Cámara que agranda la escena hasta llenar la ventana. Solo trabaja si se dibuja a menor resolución.
#[derive(Component)]
struct Enlarger;

/// La imagen que agranda.
#[derive(Component)]
struct Picture;

#[derive(Component)]
struct Notice(Timer);

fn setup(mut commands: Commands) {
    commands.spawn((
        Name::new("Ampliadora"),
        Enlarger,
        Camera2d,
        Camera { order: 1, is_active: false, ..default() },
        Msaa::Off,
        Tonemapping::None,
    ));
    let whole = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    // Detrás de todos los indicadores.
    commands.spawn((Picture, ImageNode::default(), whole, GlobalZIndex(i32::MIN), Visibility::Hidden));
    commands.spawn((
        Notice(Timer::from_seconds(NOTICE, TimerMode::Once)),
        Text::default(),
        TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(16.0)),
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.95)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
        Node { position_type: PositionType::Absolute, top: px(52), right: px(12), padding: UiRect::all(px(8)), ..default() },
        Visibility::Hidden,
    ));
}

fn choose(
    keys: Res<ButtonInput<KeyCode>>,
    mut graphics: ResMut<Graphics>,
    mut notice: Single<(&mut Notice, &mut Text, &mut Visibility)>,
) {
    if !keys.just_pressed(KeyCode::KeyG) {
        return;
    }
    graphics.chosen = (graphics.chosen + 1) % graphics.profiles.len();
    graphics.save();
    let (notice, text, visibility) = &mut *notice;
    notice.0.reset();
    text.0 = format!("Gráficos: {} ({})", graphics.current().name, graphics.current().hint);
    **visibility = Visibility::Inherited;
}

fn fade_notice(time: Res<Time>, notice: Single<(&mut Notice, &mut Visibility)>) {
    let (mut notice, mut visibility) = notice.into_inner();
    if notice.0.tick(time.delta()).just_finished() {
        *visibility = Visibility::Hidden;
    }
}

/// Aplica todo menos la resolución, de la que se ocupa `fit_canvas`.
fn apply(
    mut commands: Commands,
    graphics: Res<Graphics>,
    camera: Single<Entity, With<Orbit>>,
    mut shadows: ResMut<DirectionalLightShadowMap>,
    mut particles: ResMut<Particles>,
) {
    let profile = graphics.current();
    shadows.size = profile.shadow_map;
    particles.density = profile.particles;
    let mut camera = commands.entity(*camera);
    match profile.ambient_occlusion.level() {
        Some(quality_level) => camera.insert(ScreenSpaceAmbientOcclusion { quality_level, ..default() }),
        None => camera.remove::<ScreenSpaceAmbientOcclusion>(),
    };
    if profile.contact_shadows {
        camera.insert(ContactShadows::default());
    } else {
        camera.remove::<ContactShadows>();
    }
    let sharpening_strength = profile.sharpening;
    camera.insert(ContrastAdaptiveSharpening { enabled: sharpening_strength > 0.0, sharpening_strength, ..default() });
}

/// Si la escena se dibuja a menor resolución, va a una imagen que después se agranda. Se rehace al cambiar el tamaño de la ventana.
#[expect(clippy::too_many_arguments, reason = "sistema de Bevy")]
fn fit_canvas(
    mut commands: Commands,
    graphics: Res<Graphics>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    scene: Single<(Entity, &mut RenderTarget, &mut Projection), With<Orbit>>,
    enlarger: Single<(Entity, &mut Camera), With<Enlarger>>,
    picture: Single<(&mut ImageNode, &mut Visibility), With<Picture>>,
    mut fitted: Local<Option<(UVec2, f32)>>,
) {
    let Ok(window) = window.single() else { return };
    let scale = graphics.current().render_scale;
    let full = window.physical_size();
    if full.min_element() == 0 || *fitted == Some((full, scale)) {
        return;
    }
    *fitted = Some((full, scale));
    let ((scene, mut target, mut lens), (enlarger, mut enlarging), (mut picture, mut visibility)) =
        (scene.into_inner(), enlarger.into_inner(), picture.into_inner());
    // Bevy no revisa el tamaño de la imagen al cambiarla por otra: solo si cambia la lente.
    lens.set_changed();
    let reduced = scale < 1.0;
    enlarging.is_active = reduced;
    // Los indicadores van en la cámara que dibuja directo en la ventana.
    let (with_indicators, without) = if reduced { (enlarger, scene) } else { (scene, enlarger) };
    commands.entity(with_indicators).insert(IsDefaultUiCamera);
    commands.entity(without).remove::<IsDefaultUiCamera>();
    if !reduced {
        *target = RenderTarget::Window(WindowRef::Primary);
        *visibility = Visibility::Hidden;
        picture.image = Handle::default();
        return;
    }
    let size = (full.as_vec2() * scale).as_uvec2().max(UVec2::ONE);
    let handle = images.add(Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None));
    // Con esta escala, para el resto del juego la pantalla mide lo mismo que siempre.
    let scale_factor = window.scale_factor() * size.y as f32 / full.y as f32;
    *target = RenderTarget::Image(ImageRenderTarget { handle: handle.clone(), scale_factor });
    picture.image = handle;
    *visibility = Visibility::Inherited;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profiles_go_from_light_to_heavy() {
        let profiles = profiles();
        assert_eq!(profiles.iter().map(|profile| profile.name.as_str()).collect::<Vec<_>>(), ["medio", "alto", "ultra"]);
        for pair in profiles.windows(2) {
            assert!(pair[0].render_scale <= pair[1].render_scale);
            assert!(pair[0].shadow_map < pair[1].shadow_map && pair[0].particles < pair[1].particles);
        }
        for profile in &profiles {
            assert!((0.4..=1.0).contains(&profile.render_scale) && (0.0..=1.0).contains(&profile.sharpening), "{profile:?}");
        }
    }

    #[test]
    fn an_unknown_level_falls_back_to_the_normal_one() {
        let chosen = |name: &str| Graphics::new(Some(name.into()), None).current().name.clone();
        assert_eq!(chosen("ultra\n"), "ultra");
        assert_eq!(chosen("altísimo"), DEFAULT);
    }

    #[test]
    fn the_choice_is_remembered() {
        let file = std::env::temp_dir().join(format!("tanquetta-{}/graficos.txt", std::process::id()));
        let mut graphics = Graphics::new(None, Some(file.clone()));
        assert_eq!(graphics.current().name, DEFAULT);
        graphics.chosen = 0;
        graphics.save();
        assert_eq!(Graphics::new(None, Some(file.clone())).current().name, "medio");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
