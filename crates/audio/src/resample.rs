//! A windowed-sinc resampler for one channel (ADR 0161): brings a microphone to 48 kHz and plays a voice a little faster
//! or slower. It allocates only when made, so an audio callback may run it.

use std::f64::consts::PI;

/// Input samples each output sample is made of.
const TAPS: usize = 32;
/// The sample of the window an output with no fraction falls on; the output is this far behind the newest input.
const CENTRE: usize = TAPS / 2 - 1;
/// Fractions of a sample the filter is tabled for; between two it is interpolated.
const PHASES: usize = 128;
/// How far a filter may be off, as a share of its cutoff, before another is worth its making. At 48 kHz that is within the
/// 4 kHz above what Opus carries.
const CLOSE: f64 = 0.02;

/// Resamples one channel.
pub struct Resampler {
    /// The last inputs, oldest first.
    window: [f32; TAPS],
    /// Where the next output lies past the window's centre, in input samples.
    ahead: f64,
    /// What `table` lets through, as a share of the input's band.
    cutoff: f64,
    table: Box<[[f32; TAPS]]>,
}

impl Resampler {
    /// A resampler for `step` input samples per output sample. Above 1 it also takes out what the output cannot hold.
    pub fn new(step: f64) -> Self {
        Resampler {
            window: [0.0; TAPS],
            ahead: 0.0,
            cutoff: cutoff(step),
            table: table(cutoff(step)),
        }
    }

    /// Goes on with the filter [`Resampler::new`] makes for `step`, or one so close that nobody hears it.
    pub fn retune(&mut self, step: f64) {
        let cutoff = cutoff(step);
        if (cutoff / self.cutoff - 1.0).abs() > CLOSE {
            (self.cutoff, self.table) = (cutoff, table(cutoff));
        }
    }

    /// Takes the next input sample and gives the outputs it completes, `step` input samples apart.
    pub fn push(&mut self, sample: f32, step: f64, mut out: impl FnMut(f32)) {
        self.window.rotate_left(1);
        self.window[TAPS - 1] = sample;
        while self.ahead < 1.0 {
            let at = self.ahead * PHASES as f64;
            let (phase, between) = (at as usize, at.fract() as f32);
            let (a, b) = (&self.table[phase], &self.table[phase + 1]);
            let taps = a.iter().zip(b).map(|(a, b)| a + (b - a) * between);
            out(self.window.iter().zip(taps).map(|(s, t)| s * t).sum());
            self.ahead += step;
        }
        self.ahead -= 1.0;
    }
}

/// What the output of `step` input samples per output sample can hold of the input's band.
fn cutoff(step: f64) -> f64 {
    (1.0 / step).min(1.0)
}

/// The filter for `cutoff`, per fraction of a sample.
fn table(cutoff: f64) -> Box<[[f32; TAPS]]> {
    let tap = |phase: usize, k: usize| {
        let x = k as f64 - CENTRE as f64 - phase as f64 / PHASES as f64;
        let sinc = if x == 0.0 {
            1.0
        } else {
            (PI * cutoff * x).sin() / (PI * cutoff * x)
        };
        let window = 0.5 + 0.5 * (PI * x / (TAPS / 2) as f64).clamp(-PI, PI).cos();
        (cutoff * sinc * window) as f32
    };
    (0..=PHASES).map(|p| std::array::from_fn(|k| tap(p, k))).collect()
}
