//! Mezcladora: junta todos los sonidos en una sola señal, sin cortes.
//!
//! `rodio`, que es lo que usa Bevy, reinicia la conversión de frecuencia en cada bloque: con un motor que cambia de tono eso
//! deja unos 85 chasquidos por segundo. Acá cada grabación se lee de corrido, el volumen y el tono cambian de a poco y, si
//! suena todo junto, los picos se redondean en vez de recortarse.
//!
//! También ubica cada sonido en el espacio, que Bevy no lo hace: solo reparte entre izquierda y derecha. De un lado llega antes a
//! ese oído y con más agudos; de lejos llega apagado y mezclado con su propio eco.
//!
//! Corre en el hilo de audio. El juego le manda grabaciones por un canal y después solo mueve sus perillas.

use std::{
    num::NonZero,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

use bevy::{
    audio::{ChannelCount, Decodable, SampleRate, Source},
    prelude::*,
};

/// Muestras por canal que se calculan de una vez.
const BLOCK: usize = 256;
/// Segundos en los que un cambio de volumen o de tono se completa casi del todo.
const GLIDE: f32 = 0.012;
/// Lo mismo, para callar toda la partida al pausar.
const FADE: f32 = 0.12;
/// Por encima de esto, los picos se redondean.
const KNEE: f32 = 0.7;

/// Una grabación ya decodificada, en mono.
#[derive(Clone)]
pub struct Tape {
    pub samples: Arc<[f32]>,
    pub rate: f32,
}

/// Cómo llega un sonido a los oídos.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hearing {
    /// Volumen en cada oído: izquierdo y derecho.
    pub volume: [f32; 2],
    /// Frecuencia desde la que se pierden los agudos en cada oído, en Hz.
    pub cutoff: [f32; 2],
    /// Segundos que el oído izquierdo escucha más tarde que el derecho. Negativo, al revés.
    pub lag: f32,
    /// Volumen del eco.
    pub echo: f32,
    pub pitch: f32,
}

const KNOBS: usize = 7;

impl Hearing {
    fn values(self) -> [f32; KNOBS] {
        let Self { volume: [left, right], cutoff: [dull_left, dull_right], lag, echo, pitch } = self;
        [left, right, dull_left, dull_right, lag, echo, pitch]
    }
}

/// Lo que el juego puede cambiar mientras algo suena. Al soltarla, el sonido se apaga.
#[derive(Default)]
pub struct Knobs {
    values: [AtomicU32; KNOBS],
    finished: AtomicBool,
}

impl Knobs {
    pub fn set(&self, hearing: Hearing) {
        for (knob, value) in self.values.iter().zip(hearing.values()) {
            knob.store(value.to_bits(), Relaxed);
        }
    }

    fn get(&self) -> [f32; KNOBS] {
        self.values.each_ref().map(|knob| f32::from_bits(knob.load(Relaxed)))
    }

    pub fn finished(&self) -> bool {
        self.finished.load(Relaxed)
    }
}

struct Voice {
    /// Es del menú: suena igual aunque la partida esté en silencio.
    menu: bool,
    tape: Tape,
    knobs: Arc<Knobs>,
    looped: bool,
    /// Muestra por la que va, con fracción.
    position: f64,
    /// Valores actuales, que persiguen a los de las perillas.
    now: [f32; KNOBS],
    /// Memoria de los dos filtros de agudos de cada oído.
    dull: [[f32; 2]; 2],
}

impl Voice {
    /// Suma su parte a un bloque estéreo, y lo que va al eco. Devuelve si sigue sonando.
    fn play(&mut self, out: &mut [[f32; 2]], send: &mut [f32], rate: f32) -> bool {
        let samples = &*self.tape.samples;
        let count = samples.len();
        // Si el juego soltó la perilla, se apaga.
        let dropped = Arc::strong_count(&self.knobs) == 1;
        let mut target = self.knobs.get();
        if dropped {
            [target[0], target[1], target[5]] = [0.0; 3];
        }
        let glide = 1.0 - (-1.0 / (GLIDE * rate)).exp();
        let step = (self.tape.rate / rate) as f64;
        let at = |i: isize| match (self.looped, usize::try_from(i)) {
            (true, _) => samples[i.rem_euclid(count as isize) as usize],
            (false, Ok(i)) => samples.get(i).copied().unwrap_or(0.0),
            (false, Err(_)) => 0.0,
        };
        // Curva suave por los cuatro puntos vecinos (Catmull-Rom).
        let read = |position: f64| {
            let i = position.floor();
            let t = (position - i) as f32;
            let [a, b, c, d] = [-1, 0, 1, 2].map(|k| at(i as isize + k));
            b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        };
        let passes = [self.now[2], self.now[3]].map(|cutoff| 1.0 - (-std::f32::consts::TAU * cutoff / rate).exp());
        for (frame, send) in out.iter_mut().zip(send) {
            for (now, target) in self.now.iter_mut().zip(target) {
                *now += (target - *now) * glide;
            }
            let [left, right, _, _, lag, echo, pitch] = self.now;
            let mut both = 0.0;
            for (ear, (volume, late)) in [(left, lag.max(0.0)), (right, (-lag).max(0.0))].into_iter().enumerate() {
                let mut value = read(self.position - (late * self.tape.rate) as f64);
                for memory in &mut self.dull[ear] {
                    *memory += (value - *memory) * passes[ear];
                    value = *memory;
                }
                frame[ear] += value * volume;
                both += value * 0.5;
            }
            *send += both * echo;
            self.position += step * pitch as f64;
            if self.looped && self.position >= count as f64 {
                self.position -= count as f64;
            }
        }
        let faded = dropped && self.now[0].max(self.now[1]) < 1e-4;
        // Los últimos milisegundos que le faltan al oído más lejano.
        let tail = 0.001 * self.tape.rate as f64;
        !faded && (self.looped || self.position < count as f64 + tail)
    }
}

/// Eco del campo abierto: cuatro repeticiones que se alimentan entre sí y se van apagando, cada vez con menos agudos.
struct Echo {
    lines: [Vec<f32>; 4],
    cursors: [usize; 4],
    dull: [f32; 4],
    pass: f32,
}

impl Echo {
    /// Demora de cada repetición, en segundos. Desparejas, para que no se note un ritmo.
    const DELAYS: [f32; 4] = [0.0481, 0.0689, 0.0957, 0.1229];
    const FEEDBACK: f32 = 0.5;

    fn new(rate: f32) -> Self {
        let lines = Self::DELAYS.map(|delay| vec![0.0; (delay * rate) as usize]);
        Self { lines, cursors: [0; 4], dull: [0.0; 4], pass: 1.0 - (-std::f32::consts::TAU * 1400.0 / rate).exp() }
    }

    fn next(&mut self, input: f32) -> [f32; 2] {
        let mut heard = [0.0; 4];
        for (i, heard) in heard.iter_mut().enumerate() {
            self.dull[i] += (self.lines[i][self.cursors[i]] - self.dull[i]) * self.pass;
            *heard = self.dull[i];
        }
        let [a, b, c, d] = heard;
        // Cada línea recibe una mezcla de las cuatro que conserva la energía.
        let fed = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
        for (i, fed) in fed.into_iter().enumerate() {
            self.lines[i][self.cursors[i]] = input + fed * 0.5 * Self::FEEDBACK;
            self.cursors[i] = (self.cursors[i] + 1) % self.lines[i].len();
        }
        [a + c, b + d]
    }
}

/// Redondea los picos: hasta `KNEE` no toca nada, y nunca pasa de 1.
fn soften(x: f32) -> f32 {
    let over = x.abs() - KNEE;
    if over <= 0.0 { x } else { x.signum() * (KNEE + (1.0 - KNEE) * (over / (1.0 - KNEE)).tanh()) }
}

/// Lo que ya se mezcló, para poder revisarlo sin escuchar.
pub type Recorder = Arc<Mutex<Vec<f32>>>;

pub struct Mixer {
    incoming: Receiver<Voice>,
    voices: Vec<Voice>,
    rate: u32,
    echo: Echo,
    block: [[f32; 2]; BLOCK],
    cursor: usize,
    master: f32,
    /// Volumen de la partida, y el actual, que lo persigue.
    game: Arc<AtomicU32>,
    game_now: f32,
    recorder: Option<Recorder>,
}

impl Mixer {
    fn mix(&mut self) {
        self.voices.extend(self.incoming.try_iter());
        self.block.fill([0.0; 2]);
        let mut menu = [[0.0; 2]; BLOCK];
        let (block, mut send, rate) = (&mut self.block, [0.0; BLOCK], self.rate as f32);
        self.voices.retain_mut(|voice| {
            let playing =
                if voice.menu { voice.play(&mut menu, &mut [0.0; BLOCK], rate) } else { voice.play(block, &mut send, rate) };
            voice.knobs.finished.store(!playing, Relaxed);
            playing
        });
        let (target, glide) = (f32::from_bits(self.game.load(Relaxed)), 1.0 - (-1.0 / (FADE * rate)).exp());
        for ((frame, send), menu) in self.block.iter_mut().zip(send).zip(menu) {
            let echo = self.echo.next(send);
            self.game_now += (target - self.game_now) * glide;
            // Con la partida en marcha no toca nada: vale exactamente 1.
            let level = if target == 1.0 && self.game_now > 0.9999 { 1.0 } else { self.game_now };
            *frame = [0, 1].map(|ear| soften((frame[ear] + echo[ear]) * level + menu[ear]));
        }
        if let Some(recorder) = &self.recorder
            && let Ok(mut recorded) = recorder.lock()
        {
            recorded.extend(self.block.as_flattened());
        }
        self.block.as_flattened_mut().iter_mut().for_each(|x| *x *= self.master);
    }
}

impl Iterator for Mixer {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.cursor == BLOCK * 2 {
            self.mix();
            self.cursor = 0;
        }
        self.cursor += 1;
        Some(self.block.as_flattened()[self.cursor - 1])
    }
}

impl Source for Mixer {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        const { NonZero::new(2).unwrap() }
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(self.rate).unwrap_or(const { NonZero::new(48_000).unwrap() })
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// La mezcladora, hasta que Bevy la pone a sonar.
#[derive(Asset, TypePath)]
pub struct Output(Mutex<Option<Mixer>>);

impl Decodable for Output {
    type Decoder = Mixer;

    fn decoder(&self) -> Mixer {
        let mixer = self.0.lock().ok().and_then(|mut mixer| mixer.take());
        // Solo hay un parlante: si la pidieran de nuevo, saldría silencio.
        mixer.unwrap_or_else(|| new(48_000, 0.0, None).1)
    }
}

impl Output {
    pub fn new(mixer: Mixer) -> Self {
        Self(Mutex::new(Some(mixer)))
    }
}

/// El lado del juego: por acá entran los sonidos.
#[derive(Resource)]
pub struct Desk {
    sender: Mutex<Sender<Voice>>,
    game: Arc<AtomicU32>,
}

impl Desk {
    /// Pone una grabación. Los sonidos sueltos arrancan con todo su volumen; los continuos, desde el silencio.
    pub fn play(&self, tape: Tape, looped: bool, start: f64, hearing: Hearing) -> Arc<Knobs> {
        self.start(false, tape, looped, start, hearing)
    }

    /// Lo mismo, para los sonidos del menú.
    pub fn play_menu(&self, tape: Tape, looped: bool, hearing: Hearing) -> Arc<Knobs> {
        self.start(true, tape, looped, 0.0, hearing)
    }

    /// Volumen de todo lo que pasa en la partida, de 0 a 1.
    pub fn set_game_volume(&self, volume: f32) {
        self.game.store(volume.to_bits(), Relaxed);
    }

    fn start(&self, menu: bool, tape: Tape, looped: bool, start: f64, hearing: Hearing) -> Arc<Knobs> {
        let knobs = Arc::new(Knobs::default());
        knobs.set(hearing);
        let silent = Hearing { volume: [0.0; 2], echo: 0.0, ..hearing };
        let now = if looped { silent } else { hearing }.values();
        let position = start * tape.samples.len() as f64;
        if let Ok(sender) = self.sender.lock() {
            // Sin salida de audio no hay quien escuche, y no importa.
            _ = sender.send(Voice { menu, tape, knobs: knobs.clone(), looped, position, now, dull: [[0.0; 2]; 2] });
        }
        knobs
    }
}

/// `rate` tiene que ser la frecuencia de la placa: si no coinciden, `rodio` convierte y vuelven los chasquidos.
pub fn new(rate: u32, master: f32, recorder: Option<Recorder>) -> (Desk, Mixer) {
    let (sender, incoming) = channel();
    let (echo, block) = (Echo::new(rate as f32), [[0.0; 2]; BLOCK]);
    let game = Arc::new(AtomicU32::new(1.0f32.to_bits()));
    let desk = Desk { sender: Mutex::new(sender), game: game.clone() };
    let mixer =
        Mixer { incoming, voices: Vec::new(), rate, echo, block, cursor: BLOCK * 2, master, game, game_now: 1.0, recorder };
    (desk, mixer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f32) -> Tape {
        let samples = (0..44_100).map(|i| 0.5 * (std::f32::consts::TAU * hertz * i as f32 / 44_100.0).sin()).collect();
        Tape { samples, rate: 44_100.0 }
    }

    fn near(volume: [f32; 2], pitch: f32) -> Hearing {
        Hearing { volume, cutoff: [20_000.0; 2], lag: 0.0, echo: 0.0, pitch }
    }

    /// Al pausar se calla la partida, sin saltos, y el menú sigue sonando.
    #[test]
    fn pausing_silences_the_game_but_not_the_menu() {
        let loudest =
            |mixer: &mut Mixer, seconds: f32| mixer.take((seconds * 96_000.0) as usize).fold(0.0f32, |most, x| most.max(x.abs()));
        let (desk, mut mixer) = new(48_000, 1.0, None);
        let _engine = desk.play(tone(200.0), true, 0.0, near([0.5; 2], 1.0));
        assert!(loudest(&mut mixer, 0.5) > 0.2);
        desk.set_game_volume(0.0);
        loudest(&mut mixer, 1.5);
        assert!(loudest(&mut mixer, 0.5) < 1e-3);
        let _wind = desk.play_menu(tone(330.0), true, near([0.5; 2], 1.0));
        assert!(loudest(&mut mixer, 0.5) > 0.2);
        desk.set_game_volume(1.0);
        assert!(loudest(&mut mixer, 1.5) > 0.4);
    }

    /// Un tono que cambia de altura y de volumen, y que da varias vueltas, sale liso: sin un solo salto.
    #[test]
    fn a_tone_that_changes_stays_smooth() {
        let (desk, mut mixer) = new(48_000, 1.0, None);
        let knobs = desk.play(tone(200.0), true, 0.3, near([0.8, 0.4], 1.0));
        let mut left = Vec::new();
        for i in 0..400 {
            // Como el juego, cambia todo de golpe 60 veces por segundo.
            let wave = (i as f32 * 0.1).sin();
            // Incluso pasando de un lado al otro.
            let hearing = near([0.6 + 0.2 * wave, 0.3], 0.8 + 0.4 * wave);
            knobs.set(Hearing { lag: 0.0006 * wave, cutoff: [9000.0 + 8000.0 * wave; 2], ..hearing });
            left.extend((0..1600).map(|_| mixer.next().unwrap()).step_by(2));
        }
        // La segunda diferencia de una onda es chica; un chasquido la dispara.
        let jolt = left.windows(3).skip(4800).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max);
        let largest = 0.4 * (std::f32::consts::TAU * 240.0 / 48_000.0).powi(2);
        assert!(jolt < 2.0 * largest, "salto de {jolt}, y la onda da a lo sumo {largest}");
        assert!(left.iter().any(|x| x.abs() > 0.3));
    }

    #[test]
    fn everything_at_once_does_not_clip() {
        let (desk, mut mixer) = new(48_000, 1.0, None);
        let _knobs: Vec<_> = (0..12).map(|i| desk.play(tone(90.0 + i as f32), true, 0.0, near([0.9; 2], 1.0))).collect();
        let loudest = (0..96_000).map(|_| mixer.next().unwrap().abs()).fold(0.0, f32::max);
        assert!(loudest > 0.9 && loudest <= 1.0);
        assert_eq!(soften(0.5), 0.5);
    }

    /// Lo que viene de la derecha llega antes a ese oído, y el eco sigue cuando el sonido terminó y después se apaga.
    #[test]
    fn one_ear_hears_first_and_the_echo_dies_out() {
        let (desk, mut mixer) = new(48_000, 1.0, None);
        let click = Tape { samples: [vec![0.0; 20], vec![1.0; 20]].concat().into(), rate: 48_000.0 };
        let _knobs = desk.play(click, false, 0.0, Hearing { lag: 0.0005, echo: 0.5, ..near([0.5; 2], 1.0) });
        let heard: Vec<[f32; 2]> = (0..192_000).map(|_| [mixer.next().unwrap(), mixer.next().unwrap()]).collect();
        let first = |ear: usize| heard.iter().position(|frame| frame[ear].abs() > 0.1).unwrap();
        assert!((20..=26).contains(&(first(0) - first(1))), "{} y {}", first(0), first(1));
        let loudest = |from: usize, to: usize| heard[from..to].iter().flatten().fold(0.0, |a: f32, b| a.max(b.abs()));
        assert!(loudest(2000, 8000) > 0.01);
        assert!(loudest(150_000, 192_000) < 1e-4);
    }

    #[test]
    fn a_sound_ends_and_a_dropped_one_fades() {
        let (desk, mut mixer) = new(48_000, 1.0, None);
        let once = desk.play(tone(200.0), false, 0.0, near([0.5; 2], 1.0));
        let forever = desk.play(tone(200.0), true, 0.0, near([0.5; 2], 1.0));
        (0..110_000).for_each(|_| _ = mixer.next());
        assert!(once.finished() && !forever.finished());
        assert_eq!(mixer.voices.len(), 1);
        drop(forever);
        (0..48_000).for_each(|_| _ = mixer.next());
        assert!(mixer.voices.is_empty());
    }
}
