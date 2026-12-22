//! Loudness protection on the listener's side (design doc §13): the normaliser of one voice and the hard limiter on the
//! sum.

use crate::{CHANNELS, RATE};

/// The highest absolute sample the limiter lets out: -1 dBFS.
pub const CEILING: f32 = 0.891_25;
/// The RMS a normalised voice is brought to: -20 dBFS.
pub const TARGET: f32 = 0.1;
/// The most a normaliser amplifies: 12 dB.
pub const BOOST: f32 = 4.0;
/// Quieter than this RMS (-50 dBFS) is taken for a pause: the gain stays, so noise is not pulled up.
const PAUSE: f32 = 0.003_16;
/// Frames the limiter looks ahead, and one more than it delays: 2 ms.
const AHEAD: usize = 96;

/// The share of the way a one-pole filter goes per frame to have covered 63 % after `seconds`.
fn pole(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * RATE as f32)).exp()
}

/// Brings a voice to [`TARGET`]: down within some 10 ms, up over seconds, unchanged in pauses. The window is short and the
/// way up slow so that a voice dying away into a pause barely raises the gain.
pub struct Normaliser {
    /// Mean square over about 20 ms.
    square: f32,
    gain: f32,
    poles: [f32; 3],
}

impl Default for Normaliser {
    fn default() -> Self {
        Normaliser {
            square: 0.0,
            gain: 1.0,
            poles: [pole(0.02), pole(0.01), pole(2.0)],
        }
    }
}

impl Normaliser {
    /// Applies the gain to interleaved frames of `channels` samples; every channel of a frame gets the same.
    pub fn process(&mut self, samples: &mut [f32], channels: usize) {
        let [window, down, up] = self.poles;
        for frame in samples.chunks_exact_mut(channels) {
            let square = frame.iter().map(|s| s * s).sum::<f32>() / channels as f32;
            // The offset keeps a silent voice's mean out of the slow denormals.
            self.square += (square + 1e-20 - self.square) * window;
            let rms = self.square.sqrt();
            if rms > PAUSE {
                let want = (TARGET / rms).min(BOOST);
                self.gain += (want - self.gain) * if want < self.gain { down } else { up };
            }
            for s in frame {
                *s *= self.gain;
            }
        }
    }
}

/// A look-ahead limiter: no sample leaves above [`CEILING`], and the gain gets there in a ramp before the peak does.
pub struct Limiter {
    /// The last [`AHEAD`] frames, the gain each needs, and the gains held; all written at `at`.
    frames: [[f32; CHANNELS]; AHEAD],
    needed: [f32; AHEAD],
    held: [f32; AHEAD],
    at: usize,
    gain: f32,
    release: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Limiter {
            frames: [[0.0; CHANNELS]; AHEAD],
            needed: [1.0; AHEAD],
            held: [1.0; AHEAD],
            at: 0,
            gain: 1.0,
            release: pole(0.1),
        }
    }
}

impl Limiter {
    /// Frames the output is behind the input.
    pub const DELAY: usize = AHEAD - 1;

    /// Limits interleaved stereo frames in place.
    pub fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<CHANNELS>().0 {
            let peak = frame.iter().fold(0.0f32, |p, s| p.max(s.abs()));
            self.frames[self.at].copy_from_slice(frame);
            self.needed[self.at] = if peak > CEILING { CEILING / peak } else { 1.0 };
            // Held gains stay at or below every need in the window, so the mean of the window that starts with a
            // frame is at or below that frame's need when it leaves.
            let need = self.needed.iter().fold(1.0f32, |m, &n| m.min(n));
            self.gain = need.min(self.gain + (1.0 - self.gain) * self.release);
            self.held[self.at] = self.gain;
            let gain = self.held.iter().sum::<f32>() / AHEAD as f32;
            self.at = (self.at + 1) % AHEAD;
            for (out, s) in frame.iter_mut().zip(self.frames[self.at]) {
                // The clamp only takes the rounding of the mean.
                *out = (s * gain).clamp(-CEILING, CEILING);
            }
        }
    }
}
