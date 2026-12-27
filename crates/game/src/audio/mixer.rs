//! Mezcladora: junta todos los sonidos en una sola señal, sin cortes.
//!
//! `rodio`, que es lo que usa Bevy, reinicia la conversión de frecuencia en cada bloque: con un motor que cambia de tono eso
//! deja unos 85 chasquidos por segundo. Acá cada grabación se lee de corrido, el volumen y el tono cambian de a poco y, si
//! suena todo junto, los picos se redondean en vez de recortarse.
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
/// Por encima de esto, los picos se redondean.
const KNEE: f32 = 0.7;

/// Una grabación ya decodificada, en mono.
#[derive(Clone)]
pub struct Tape {
    pub samples: Arc<[f32]>,
    pub rate: f32,
}

/// Lo que el juego puede cambiar mientras algo suena. Al soltarla, el sonido se apaga.
#[derive(Default)]
pub struct Knobs {
    left: AtomicU32,
    right: AtomicU32,
    pitch: AtomicU32,
    finished: AtomicBool,
}

impl Knobs {
    pub fn set(&self, [left, right]: [f32; 2], pitch: f32) {
        self.left.store(left.to_bits(), Relaxed);
        self.right.store(right.to_bits(), Relaxed);
        self.pitch.store(pitch.to_bits(), Relaxed);
    }

    fn get(&self) -> [f32; 3] {
        [&self.left, &self.right, &self.pitch].map(|knob| f32::from_bits(knob.load(Relaxed)))
    }

    pub fn finished(&self) -> bool {
        self.finished.load(Relaxed)
    }
}

struct Voice {
    tape: Tape,
    knobs: Arc<Knobs>,
    looped: bool,
    /// Muestra por la que va, con fracción.
    position: f64,
    /// Volúmenes y tono actuales, que persiguen a los de las perillas.
    now: [f32; 3],
}

impl Voice {
    /// Suma su parte a un bloque estéreo. Devuelve si sigue sonando.
    fn play(&mut self, out: &mut [f32], rate: f32) -> bool {
        let samples = &*self.tape.samples;
        let count = samples.len();
        // Si el juego soltó la perilla, se apaga.
        let dropped = Arc::strong_count(&self.knobs) == 1;
        let [left, right, pitch] = self.knobs.get();
        let target = if dropped { [0.0, 0.0, pitch] } else { [left, right, pitch] };
        let glide = 1.0 - (-1.0 / (GLIDE * rate)).exp();
        let step = (self.tape.rate / rate) as f64;
        let at = |i: isize| match (self.looped, usize::try_from(i)) {
            (true, _) => samples[i.rem_euclid(count as isize) as usize],
            (false, Ok(i)) => samples.get(i).copied().unwrap_or(0.0),
            (false, Err(_)) => 0.0,
        };
        for frame in out.as_chunks_mut::<2>().0 {
            for (now, target) in self.now.iter_mut().zip(target) {
                *now += (target - *now) * glide;
            }
            // Curva suave por los cuatro puntos vecinos (Catmull-Rom).
            let i = self.position.floor();
            let t = (self.position - i) as f32;
            let [a, b, c, d] = [-1, 0, 1, 2].map(|k| at(i as isize + k));
            let value = b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)));
            frame[0] += value * self.now[0];
            frame[1] += value * self.now[1];
            self.position += step * self.now[2] as f64;
            if self.looped && self.position >= count as f64 {
                self.position -= count as f64;
            }
        }
        let faded = dropped && self.now[0].max(self.now[1]) < 1e-4;
        !faded && (self.looped || self.position < count as f64)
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
    block: [f32; BLOCK * 2],
    cursor: usize,
    master: f32,
    recorder: Option<Recorder>,
}

impl Mixer {
    fn mix(&mut self) {
        self.voices.extend(self.incoming.try_iter());
        self.block.fill(0.0);
        let (block, rate) = (&mut self.block, self.rate as f32);
        self.voices.retain_mut(|voice| {
            let playing = voice.play(block, rate);
            voice.knobs.finished.store(!playing, Relaxed);
            playing
        });
        self.block.iter_mut().for_each(|x| *x = soften(*x));
        if let Some(recorder) = &self.recorder
            && let Ok(mut recorded) = recorder.lock()
        {
            recorded.extend(self.block);
        }
        self.block.iter_mut().for_each(|x| *x *= self.master);
    }
}

impl Iterator for Mixer {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.cursor == self.block.len() {
            self.mix();
            self.cursor = 0;
        }
        self.cursor += 1;
        Some(self.block[self.cursor - 1])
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
pub struct Desk(Mutex<Sender<Voice>>);

impl Desk {
    /// Pone una grabación. Los sonidos sueltos arrancan con todo su volumen; los continuos, desde el silencio.
    pub fn play(&self, tape: Tape, looped: bool, start: f64, volume: [f32; 2], pitch: f32) -> Arc<Knobs> {
        let knobs = Arc::new(Knobs::default());
        knobs.set(volume, pitch);
        let now = if looped { [0.0, 0.0, pitch] } else { [volume[0], volume[1], pitch] };
        let position = start * tape.samples.len() as f64;
        if let Ok(sender) = self.0.lock() {
            // Sin salida de audio no hay quien escuche, y no importa.
            _ = sender.send(Voice { tape, knobs: knobs.clone(), looped, position, now });
        }
        knobs
    }
}

/// `rate` tiene que ser la frecuencia de la placa: si no coinciden, `rodio` convierte y vuelven los chasquidos.
pub fn new(rate: u32, master: f32, recorder: Option<Recorder>) -> (Desk, Mixer) {
    let (sender, incoming) = channel();
    let block = [0.0; BLOCK * 2];
    let mixer = Mixer { incoming, voices: Vec::new(), rate, block, cursor: BLOCK * 2, master, recorder };
    (Desk(Mutex::new(sender)), mixer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f32) -> Tape {
        let samples = (0..44_100).map(|i| 0.5 * (std::f32::consts::TAU * hertz * i as f32 / 44_100.0).sin()).collect();
        Tape { samples, rate: 44_100.0 }
    }

    /// Un tono que cambia de altura y de volumen, y que da varias vueltas, sale liso: sin un solo salto.
    #[test]
    fn a_tone_that_changes_stays_smooth() {
        let (desk, mut mixer) = new(48_000, 1.0, None);
        let knobs = desk.play(tone(200.0), true, 0.3, [0.8, 0.4], 1.0);
        let mut left = Vec::new();
        for i in 0..400 {
            // Como el juego, cambia todo de golpe 60 veces por segundo.
            let wave = (i as f32 * 0.1).sin();
            knobs.set([0.6 + 0.2 * wave, 0.3], 0.8 + 0.4 * wave);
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
        let _knobs: Vec<_> = (0..12).map(|i| desk.play(tone(90.0 + i as f32), true, 0.0, [0.9; 2], 1.0)).collect();
        let loudest = (0..96_000).map(|_| mixer.next().unwrap().abs()).fold(0.0, f32::max);
        assert!(loudest > 0.9 && loudest <= 1.0);
        assert_eq!(soften(0.5), 0.5);
    }

    #[test]
    fn a_sound_ends_and_a_dropped_one_fades() {
        let (desk, mut mixer) = new(48_000, 1.0, None);
        let once = desk.play(tone(200.0), false, 0.0, [0.5; 2], 1.0);
        let forever = desk.play(tone(200.0), true, 0.0, [0.5; 2], 1.0);
        (0..110_000).for_each(|_| _ = mixer.next());
        assert!(once.finished() && !forever.finished());
        assert_eq!(mixer.voices.len(), 1);
        drop(forever);
        (0..48_000).for_each(|_| _ = mixer.next());
        assert!(mixer.voices.is_empty());
    }
}
