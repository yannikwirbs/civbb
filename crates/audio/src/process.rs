//! What the microphone's sound goes through before Opus (design doc §13, ADR 0187): the echo of what is played here is taken
//! out, then noise, then a quiet voice is raised. Runs on the voice thread, 20 ms at a time; it allocates.

use std::panic::{AssertUnwindSafe, catch_unwind};

use nnnoiseless::DenoiseState;
use sonora::config::{
    AdaptiveDigital, EchoCanceller, GainController2, MaxProcessingRate, Pipeline, TransparentModeType,
};
use sonora::{AudioProcessing, Config, StreamConfig};

use crate::RATE;
use crate::opus::FRAME;

/// Samples every part works on at once: 10 ms.
const BLOCK: usize = RATE as usize / 100;
/// A voice's peaks are raised to this far below full scale, in dB. Its RMS is then -27 to -20 dBFS, from where the listener's
/// normaliser (-20 dBFS, at most +12 dB) has little left to do.
const HEADROOM: f32 = 8.0;
/// The most a voice is raised, in dB.
const RAISE: f32 = 30.0;
/// `DenoiseState` counts in 16-bit samples.
const FULL: f32 = 32_768.0;
/// Added to the noise suppressor's input with alternating sign, -150 dBFS: digital silence leaves denormal numbers in its
/// filter, which make it seven times slower.
const DITHER: f32 = 1e-3;

/// Which parts are on. By default all are: whoever causes echo or noise does not hear it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    /// Echo cancellation: the others' voices from the speakers do not go back to them.
    pub echo: bool,
    /// Noise suppression.
    pub noise: bool,
    /// Automatic gain.
    pub gain: bool,
}

impl Parts {
    /// The microphone as it is.
    pub const NONE: Parts = Parts {
        echo: false,
        noise: false,
        gain: false,
    };
}

impl Default for Parts {
    fn default() -> Self {
        Parts {
            echo: true,
            noise: true,
            gain: true,
        }
    }
}

/// Processes one microphone. With every part off it changes nothing and adds no delay; the echo canceller adds 9 ms and the
/// noise suppressor 10.
#[derive(Default)]
pub struct Processor {
    echo: Option<AudioProcessing>,
    noise: Option<Box<DenoiseState<'static>>>,
    gain: Option<AudioProcessing>,
    /// What was played and does not fill a block yet.
    played: Vec<f32>,
}

impl Processor {
    /// A processor with `parts` on.
    pub fn new(parts: Parts) -> Processor {
        let mut processor = Processor::default();
        processor.set(parts);
        processor
    }

    /// Switches parts on, which then start afresh, or off. The others go on.
    pub fn set(&mut self, parts: Parts) {
        fn switch<T>(part: &mut Option<T>, on: bool, new: fn() -> T) {
            if on != part.is_some() {
                *part = on.then(new);
            }
        }
        switch(&mut self.echo, parts.echo, echo_canceller);
        switch(&mut self.noise, parts.noise, DenoiseState::new);
        switch(&mut self.gain, parts.gain, automatic_gain);
    }

    /// The parts that are on.
    pub fn parts(&self) -> Parts {
        Parts {
            echo: self.echo.is_some(),
            noise: self.noise.is_some(),
            gain: self.gain.is_some(),
        }
    }

    /// Takes what the device was given to play ([`crate::mixer::Control::played`]) since the last call, before the frames
    /// recorded meanwhile. How far the microphone is behind it is found out, up to half a second.
    pub fn played(&mut self, samples: &[f32]) {
        if self.echo.is_none() {
            self.played.clear();
            return;
        }
        self.played.extend_from_slice(samples);
        let (blocks, rest) = self.played.as_chunks::<BLOCK>();
        let echo = &mut self.echo;
        for block in blocks {
            guarded(echo, echo_canceller, |e| {
                e.process_render_f32(&[block.as_slice()], &mut [&mut [0.0; BLOCK]])
                    .is_ok()
            });
        }
        let done = self.played.len() - rest.len();
        self.played.drain(..done);
    }

    /// Forgets how what is played gets to the microphone, for when either is another device. The echo canceller also finds
    /// that out itself, but until then, for 2 to 3 s, it lets most of the echo through.
    pub fn restart(&mut self) {
        self.played.clear();
        if let Some(echo) = &mut self.echo {
            *echo = echo_canceller();
        }
    }

    /// Processes the next 20 ms of the microphone. What is not finite counts as silence.
    pub fn process(&mut self, frame: &mut [f32; FRAME]) {
        if self.parts() == Parts::NONE {
            return;
        }
        for block in frame.as_chunks_mut::<BLOCK>().0 {
            // One such sample would stay in the echo canceller's filters for ever.
            *block = block.map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 });
            let mut out = [0.0; BLOCK];
            if guarded(&mut self.echo, echo_canceller, |e| {
                e.process_capture_f32(&[block.as_slice()], &mut [&mut out]).is_ok()
            }) {
                *block = out;
            }
            if guarded(&mut self.noise, DenoiseState::new, |n| {
                let mut sign = DITHER;
                let loud = block.map(|s| {
                    sign = -sign;
                    s * FULL + sign
                });
                n.process_frame(&mut out, &loud);
                true
            }) {
                *block = out.map(|s| s / FULL);
            }
            if guarded(&mut self.gain, automatic_gain, |g| {
                g.process_capture_f32(&[block.as_slice()], &mut [&mut out]).is_ok()
            }) {
                *block = out;
            }
        }
    }
}

/// Whether `run` succeeds with what is in `part`. A panic is caught and `part` starts afresh: what is played here comes from
/// strangers, and the thread also plays their voices.
fn guarded<T>(part: &mut Option<T>, new: fn() -> T, run: impl FnOnce(&mut T) -> bool) -> bool {
    let Some(inner) = part else {
        return false;
    };
    let done = catch_unwind(AssertUnwindSafe(|| run(inner)));
    if done.is_err() {
        *part = Some(new());
    }
    done.unwrap_or(false)
}

fn echo_canceller() -> AudioProcessing {
    part(Config {
        echo_canceller: Some(EchoCanceller {
            // Notices headphones, where there is no echo, sooner than the default.
            transparent_mode: TransparentModeType::Hmm,
            ..EchoCanceller::default()
        }),
        ..Config::default()
    })
}

fn automatic_gain() -> AudioProcessing {
    part(Config {
        gain_controller2: Some(GainController2 {
            adaptive_digital: Some(AdaptiveDigital {
                headroom_db: HEADROOM,
                max_gain_db: RAISE,
                // Until it has heard a voice, the listener's normaliser raises it.
                initial_gain_db: 0.0,
                ..AdaptiveDigital::default()
            }),
            ..GainController2::default()
        }),
        ..Config::default()
    })
}

/// WebRTC's audio processing with `config`, for one channel at 48 kHz.
fn part(config: Config) -> AudioProcessing {
    let one = StreamConfig::new(RATE, 1);
    let config = Config {
        pipeline: Pipeline {
            maximum_internal_processing_rate: MaxProcessingRate::Rate48kHz,
            ..Pipeline::default()
        },
        ..config
    };
    AudioProcessing::builder()
        .config(config)
        .capture_config(one)
        .render_config(one)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_in_a_part_starts_it_afresh() {
        let mut part = Some(7);
        assert!(guarded(&mut part, || 1, |p| *p == 7));
        assert!(!guarded(&mut part, || 1, |_| panic!("a sound the part cannot take")));
        assert_eq!(part, Some(1));
        assert!(!guarded(&mut None, || 1, |_| unreachable!("the part is off")));
    }
}
