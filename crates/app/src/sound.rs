//! Zuggeräusche, vollständig zur Laufzeit erzeugt – keine Audiodateien.

use std::{
    num::NonZero,
    sync::mpsc::{self, Sender},
    thread,
};

use rodio::{DeviceSinkBuilder, buffer::SamplesBuffer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Move,
    Capture,
    Check,
    Success,
    Fail,
    End,
}

/// Das Audiogerät lebt in einem eigenen Thread. Fehlt es, bleibt die App stumm.
pub struct Sounds {
    tx: Sender<Sound>,
}

const RATE: u32 = 44_100;

impl Sounds {
    pub fn new() -> Sounds {
        let (tx, rx) = mpsc::channel::<Sound>();
        thread::spawn(move || {
            // Erst beim ersten Ton öffnen: blockiert den Start nicht.
            let Ok(first) = rx.recv() else { return };
            let Ok(mut sink) = DeviceSinkBuilder::open_default_sink() else {
                return;
            };
            sink.log_on_drop(false);
            for s in std::iter::once(first).chain(rx) {
                let (Some(ch), Some(rate)) = (NonZero::new(1), NonZero::new(RATE)) else {
                    return;
                };
                sink.mixer().add(SamplesBuffer::new(ch, rate, synth(s)));
            }
        });
        Sounds { tx }
    }

    pub fn play(&self, s: Sound) {
        let _ = self.tx.send(s);
    }
}

fn synth(s: Sound) -> Vec<f32> {
    match s {
        Sound::Move => wood(190., 0.09, 0.5),
        Sound::Capture => mix(wood(150., 0.11, 0.55), wood(320., 0.05, 0.4), 0.018),
        Sound::Check => mix(wood(210., 0.09, 0.4), tone(740., 0.16, 0.16), 0.02),
        Sound::Success => mix(tone(659., 0.14, 0.2), tone(988., 0.28, 0.2), 0.09),
        Sound::Fail => mix(tone(233., 0.16, 0.24), tone(175., 0.26, 0.24), 0.1),
        Sound::End => mix(
            mix(tone(523., 0.3, 0.16), tone(659., 0.3, 0.16), 0.1),
            tone(784., 0.5, 0.16),
            0.2,
        ),
    }
}

fn samples(seconds: f32) -> impl Iterator<Item = f32> {
    (0..(seconds * RATE as f32) as u32).map(|i| i as f32 / RATE as f32)
}

/// Kurzer Holzklang: schnell abklingender Ton mit etwas Rauschen im Anschlag.
fn wood(freq: f32, len: f32, gain: f32) -> Vec<f32> {
    let mut seed = 0x2545_F491_u32;
    samples(len)
        .map(|t| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = seed as f32 / u32::MAX as f32 * 2. - 1.;
            let body = (t * freq * std::f32::consts::TAU).sin() * (-t * 55.).exp();
            let over = (t * freq * 2.76 * std::f32::consts::TAU).sin() * (-t * 90.).exp() * 0.4;
            (body + over + noise * (-t * 400.).exp() * 0.6) * gain
        })
        .collect()
}

fn tone(freq: f32, len: f32, gain: f32) -> Vec<f32> {
    samples(len)
        .map(|t| {
            let envelope = (t * 200.).min(1.) * (-t * 4.5 / len).exp();
            (t * freq * std::f32::consts::TAU).sin() * envelope * gain
        })
        .collect()
}

fn mix(mut a: Vec<f32>, b: Vec<f32>, delay: f32) -> Vec<f32> {
    let offset = (delay * RATE as f32) as usize;
    a.resize(a.len().max(offset + b.len()), 0.);
    for (i, v) in b.into_iter().enumerate() {
        a[offset + i] += v;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_do_not_clip_and_fade_out() {
        for s in [
            Sound::Move,
            Sound::Capture,
            Sound::Check,
            Sound::Success,
            Sound::Fail,
            Sound::End,
        ] {
            let v = synth(s);
            assert!(v.iter().all(|x| x.abs() <= 1.0), "{s:?}");
            assert!(v.last().unwrap().abs() < 0.05, "{s:?}");
        }
    }
}
