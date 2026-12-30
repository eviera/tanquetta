//! Cómo sale lo que dice el comandante: por los auriculares del tanque, y escrito abajo con su traducción.

use std::sync::Arc;

use bevy::{
    audio::{Decodable, Source},
    platform::collections::HashMap,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

use super::{
    Said,
    speech::{Tongue, Voice},
};
use crate::{
    audio::{Desk, Knobs, Tape, by_radio},
    binoculars::Eyepiece,
    lang::Lang,
    menu::Menu,
    mission::Mission,
    weapons::Dice,
    world::{Restart, Restarting},
};

/// Segundos entre una parte de la frase y la siguiente.
pub const BREATH: f32 = 0.11;
/// Volumen de la voz. ESTIMADO: se tiene que entender con el motor propio a fondo.
const VOLUME: f32 = 1.5;
/// Segundos que lo escrito queda después de que se calla, y lo que tarda en irse.
const LINGER: f32 = 3.0;
const FADE: f32 = 0.5;

pub struct VoicePlugin {
    /// Escribe lo que dice.
    pub subtitles: bool,
}

impl Plugin for VoicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Voices>().add_systems(Update, (load, speak.after(super::decide)).chain().after(Restarting));
        if self.subtitles {
            app.add_systems(Startup, spawn).add_systems(Update, (write, fade).chain().after(super::decide));
        }
    }
}

/// Una voz: primero el archivo, después se descomprime aparte, para no trabar el juego.
enum Reel {
    Waiting(Handle<AudioSource>),
    Unpacking(Task<Tape>),
    Ready(Tape),
}

#[derive(Resource, Default)]
struct Voices {
    reels: HashMap<Voice, Reel>,
    /// Lo que está diciendo. Al soltarlo se calla.
    speaking: Option<Arc<Knobs>>,
}

/// Trae la voz de esta partida.
fn load(
    commander: Res<super::Commander>,
    assets: Res<AssetServer>,
    sources: Res<Assets<AudioSource>>,
    mut voices: ResMut<Voices>,
) {
    let Some(voice) = commander.voice() else { return };
    let reel = voices.reels.entry(voice).or_insert_with(|| Reel::Waiting(assets.load(voice.file())));
    match reel {
        Reel::Waiting(handle) => {
            if let Some(source) = sources.get(&*handle).cloned() {
                *reel = Reel::Unpacking(AsyncComputeTaskPool::get().spawn(async move {
                    let decoder = source.decoder();
                    let rate = decoder.sample_rate().get() as f32;
                    Tape { samples: decoder.collect(), rate }
                }));
            }
        }
        Reel::Unpacking(task) => {
            if let Some(tape) = check_ready(task) {
                *reel = Reel::Ready(tape);
            }
        }
        Reel::Ready(_) => {}
    }
}

/// Une los pedazos de la grabación, con un respiro entre uno y otro.
fn splice(reel: &Tape, takes: &[(f32, f32)]) -> Tape {
    let index = |seconds: f32| ((seconds * reel.rate) as usize).min(reel.samples.len());
    let breath = vec![0.0; index(BREATH)];
    let pieces: Vec<&[f32]> = takes.iter().map(|&(at, long)| &reel.samples[index(at)..index(at + long)]).collect();
    Tape { samples: pieces.join(&breath[..]).into(), rate: reel.rate }
}

fn speak(
    desk: Option<Res<Desk>>,
    mut said: MessageReader<Said>,
    mut restarts: MessageReader<Restart>,
    mut voices: ResMut<Voices>,
) {
    if restarts.read().count() > 0 {
        voices.speaking = None;
    }
    let (Some(Said { voice, takes, .. }), Some(desk)) = (said.read().last(), desk) else { return };
    if let Some(Reel::Ready(reel)) = voices.reels.get(voice)
        && !takes.is_empty()
    {
        // Si todavía hablaba, lo nuevo lo interrumpe.
        voices.speaking = Some(desk.play(splice(reel, takes), false, 0.0, by_radio(VOLUME)));
    }
}

/// Lo que gritó y, abajo, su traducción.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Line {
    Shout,
    Translation,
}

#[derive(Component)]
struct Subtitle {
    /// Segundos que le quedan.
    left: f32,
}

fn spawn(mut commands: Commands) {
    let frame = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(3),
        ..default()
    };
    commands.spawn((Subtitle { left: 0.0 }, frame, Visibility::Hidden)).with_children(|frame| {
        for (line, size) in [(Line::Shout, 21.0), (Line::Translation, 16.0)] {
            frame.spawn((
                line,
                Text::default(),
                TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(size)),
                TextColor(Color::NONE),
                TextShadow { offset: Vec2::splat(1.5), color: Color::BLACK },
            ));
        }
    });
}

fn write(
    lang: Res<Lang>,
    mut said: MessageReader<Said>,
    mut restarts: MessageReader<Restart>,
    mut subtitle: Single<&mut Subtitle>,
    mut lines: Query<(&Line, &mut Text)>,
) {
    if restarts.read().count() > 0 {
        subtitle.left = 0.0;
    }
    let Some(said) = said.read().last() else { return };
    subtitle.left = said.lasts + LINGER;
    for (line, mut text) in &mut lines {
        text.0 = match line {
            Line::Shout => said.words.clone(),
            Line::Translation => said.translation(*lang).unwrap_or_default(),
        };
    }
}

fn fade(
    time: Res<Time>,
    menu: Option<Res<Menu>>,
    mission: Option<Res<Mission>>,
    eyepiece: Eyepiece,
    mut subtitle: Single<(&mut Subtitle, &mut Visibility, &mut Node)>,
    mut lines: Query<(&Line, &mut TextColor, &mut TextShadow)>,
) {
    let (subtitle, visibility, node) = &mut *subtitle;
    subtitle.left = (subtitle.left - time.delta_secs()).max(0.0);
    let covered = menu.is_some_and(|menu| menu.open()) || mission.is_some_and(|mission| mission.over());
    let shown = subtitle.left > 0.0 && !covered;
    visibility.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
    if !shown {
        return;
    }
    // Arriba de los recuadros de la munición. Por la mira y los binoculares, entre el blanco y los números de la escala.
    let bottom = if eyepiece.up() { percent(21) } else { px(98) };
    if node.bottom != bottom {
        node.bottom = bottom;
    }
    let alpha = (subtitle.left / FADE).min(1.0);
    for (line, mut color, mut shadow) in &mut lines {
        color.0 = match line {
            Line::Shout => Color::srgba(1.0, 0.85, 0.45, alpha),
            Line::Translation => Color::srgba(1.0, 1.0, 1.0, 0.95 * alpha),
        };
        shadow.color = Color::srgba(0.0, 0.0, 0.0, alpha);
    }
}

impl Said {
    fn translation(&self, lang: Lang) -> Option<String> {
        match self.call {
            Some(call) => call.translation(self.tongue, lang),
            // Lo hirieron: no hay grito, solo el aviso.
            None => Some(
                lang.of(("The commander is down: nobody answers", "El comandante está fuera de combate: nadie contesta")).into(),
            ),
        }
    }
}

/// Arma el mensaje de un grito y calcula cuánto dura.
pub fn utter(voice: Voice, tongue: Tongue, call: super::speech::Call, dice: &mut Dice) -> Said {
    let (words, takes) = voice.say(call, |count| ((dice.roll() * count as f64) as usize).min(count - 1));
    let lasts = takes.iter().map(|&(_, long)| long + BREATH).sum();
    Said { voice, tongue, call: Some(call), words, takes, lasts }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_are_joined_with_a_breath_between_them() {
        let samples: Vec<f32> = (0..1000).map(|i| i as f32).collect();
        let reel = Tape { samples: samples.into(), rate: 100.0 };
        let tape = splice(&reel, &[(1.0, 0.5), (5.0, 0.2)]);
        assert_eq!(tape.samples.len(), 50 + 11 + 20);
        assert_eq!((tape.samples[0], tape.samples[49], tape.samples[55], tape.samples[61]), (100.0, 149.0, 0.0, 500.0));
        // Un pedazo que se pasa del final no rompe nada.
        assert_eq!(splice(&reel, &[(9.5, 3.0)]).samples.len(), 50);
    }
}
