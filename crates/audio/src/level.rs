//! Loudness protection on the listener's side (design doc §13): the guard of one voice after a loss, its normaliser, and the
//! hard limiter on the sum.

use crate::opus::{FRAME, power};
use crate::{CHANNELS, RATE};

/// The highest absolute sample the limiter lets out: -1 dBFS.
pub const CEILING: f32 = 0.891_25;
/// The RMS a normalised voice is brought to: -20 dBFS.
pub const TARGET: f32 = 0.1;
/// The most a normaliser amplifies: 12 dB.
pub const BOOST: f32 = 4.0;
/// Quieter than this RMS (-50 dBFS) is taken for a pause: the gain stays, so noise is not pulled up.
const PAUSE: f32 = 0.003_16;
/// Samples the guard measures at once, and over which its gain moves: 5 ms.
const BLOCK: usize = FRAME / 4;
/// How much more power than its loudest a voice may have after a loss: 3 dB.
const MARGIN: f32 = 2.0;
/// Frames without anything too loud after which the codec counts as settled: 5 s. On a pure tone its error can lie hidden
/// for more than 4 s and then blow up.
const SETTLING: u32 = 250;
/// What the loudest grows by per louder frame until then: 3 dB a second, so that who really got louder is let through.
const LEARN: f32 = 1.013_9;
/// What is left of the loudest after a frame that is quieter: 0.5 dB a second less.
const FORGET: f32 = 0.997_7;
/// The loudest never counts for less than this mean square (-32 dBFS): what the normaliser makes a common voice of is no
/// blast, and the first word after a long quiet must not be swallowed.
const FAINTEST: f32 = (TARGET / BOOST) * (TARGET / BOOST);
/// Frames the limiter looks ahead, and one more than it delays: 2 ms.
const AHEAD: usize = 96;

/// The share of the way a one-pole filter goes per frame to have covered 63 % after `seconds`.
fn pole(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * RATE as f32)).exp()
}

/// Keeps a voice from coming back too loud after a loss (ADR 0176): until the codec has settled, it gets hardly louder than
/// the loudest it was lately. A codec that joins a voice midway has missed something too. Once it has settled, nothing is
/// changed until the next loss.
pub struct Guard {
    /// The mean square of the loudest [`BLOCK`] lately. It begins as that of a common voice, whose loudest moments are 3 dB and
    /// more over its mean.
    loudest: f32,
    /// Frames until the codec counts as settled.
    unsettled: u32,
    /// At the end of the last frame.
    gain: f32,
}

impl Default for Guard {
    fn default() -> Self {
        Guard {
            loudest: 2.0 * TARGET * TARGET,
            unsettled: SETTLING,
            gain: 1.0,
        }
    }
}

impl Guard {
    /// Says that the codec missed something before the frame processed next.
    pub fn unsettle(&mut self) {
        self.unsettled = SETTLING;
    }

    /// Takes the next frame of the voice, and turns it down if it is a blast.
    pub fn process(&mut self, frame: &mut [f32; FRAME]) {
        let loud = frame
            .as_chunks::<BLOCK>()
            .0
            .iter()
            .map(|b| power(b))
            .fold(0.0, f32::max);
        let settled = self.unsettled == 0;
        let most = self.loudest * MARGIN;
        let gain = if settled || loud <= most {
            self.unsettled = self.unsettled.saturating_sub(1);
            1.0
        } else {
            self.unsettle();
            (most / loud).sqrt()
        };
        if gain < 1.0 || self.gain < 1.0 {
            for (i, s) in frame.iter_mut().enumerate() {
                *s *= self.gain + (gain - self.gain) * ((i + 1) as f32 / BLOCK as f32).min(1.0);
            }
        }
        self.gain = gain;
        if loud > self.loudest {
            self.loudest = if settled { loud } else { loud.min(self.loudest * LEARN) };
        } else if loud > PAUSE * PAUSE {
            self.loudest = (self.loudest * FORGET).max(FAINTEST);
        }
    }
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
