//! Lip sync (design doc §7, ADR 0172): the viseme of a voice from the outline of its spectrum, 20 ms at a time, by rules
//! and textbook vowels instead of a trained model.

use std::f32::consts::{PI, TAU};

use civbb_format::face::Viseme;

use crate::RATE;
use crate::opus::{FRAME, power};
use crate::resample::Resampler;

/// Speech has little above 8 kHz: every third sample is enough.
const STEP: usize = 3;
/// Samples looked at once, 30 ms: a frame and the end of the one before.
const WINDOW: usize = FRAME / STEP * 3 / 2;
/// Coefficients of the all-pole model whose outline stands for the spectrum: two for each resonance of the mouth below
/// 8 kHz and some for the tilt. Too few to follow the single harmonics of a voice.
const ORDER: usize = 16;
/// Points of the outline, 250 Hz apart from 125 Hz on.
const POINTS: usize = 32;
/// Those a vowel shows in, up to 3.4 kHz.
const VOWEL: usize = 14;
/// How much each sample loses of the one before, to even out a voice's tilt.
const TILT: f32 = 0.95;
/// Decibels a point of the outline counts for at most, above or below the mean.
const RANGE: f32 = 15.0;
/// `Voice` per RMS: speech at -14 dBFS is 1 (ADR 0161).
const LEVEL: f32 = 5.0;
/// What a voice is compared with is never below this, in dBFS.
const FAINTEST: f32 = -38.0;
/// Whatever is quieter than this, in dBFS, is a room, as for the normaliser ([`crate::level`]).
const ROOM: f32 = -50.0;
/// The share of the way per frame to a louder level: a knock on the microphone does not count for much.
const RISE: f32 = 0.2;
/// Decibels a second by which a loud moment is forgotten.
const FORGET: f32 = 3.0;

/// The first three resonances of the mouth in Hz for each vowel, and for the American r: between the means of 33 men
/// and of 28 women, whose lie a sixth higher (Peterson and Barney, 1952).
const VOWELS: [(Viseme, [f32; 3]); 6] = [
    (Viseme::Aa, [790.0, 1150.0, 2620.0]),
    (Viseme::E, [570.0, 2070.0, 2720.0]),
    (Viseme::I, [290.0, 2530.0, 3160.0]),
    (Viseme::O, [580.0, 880.0, 2560.0]),
    (Viseme::U, [330.0, 910.0, 2450.0]),
    (Viseme::Rr, [490.0, 1490.0, 1820.0]),
];

/// What a mouth does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouth {
    /// Its shape.
    pub viseme: Viseme,
    /// How loud it talks, 0 to 1: the legacy `Voice`.
    pub level: f32,
}

impl Mouth {
    /// Closed and silent.
    pub const REST: Mouth = Mouth {
        viseme: Viseme::Sil,
        level: 0.0,
    };
}

/// Reads the lips of one voice.
pub struct Lips {
    resampler: Resampler,
    window: [f32; WINDOW],
    /// How loud the voice gets in dBFS: the measure for its single frames.
    loudest: f32,
    /// What the last frame looked like. A shape is taken on when two frames in a row show it.
    seen: Viseme,
    shape: Viseme,
    /// The outlines of [`VOWELS`].
    vowels: [[f32; VOWEL]; VOWELS.len()],
}

impl Default for Lips {
    fn default() -> Self {
        Lips {
            resampler: Resampler::new(STEP as f64),
            window: [0.0; WINDOW],
            loudest: FAINTEST,
            seen: Viseme::Sil,
            shape: Viseme::Sil,
            vowels: VOWELS.map(|(_, resonances)| outline(resonances)),
        }
    }
}

impl Lips {
    /// The mouth during the next `frame` of the voice. Allocates nothing.
    pub fn read(&mut self, frame: &[f32; FRAME]) -> Mouth {
        let frame = frame.map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 });
        self.window.copy_within(FRAME / STEP.., 0);
        let mut new = self.window[WINDOW - FRAME / STEP..].iter_mut();
        for s in frame {
            self.resampler.push(s, STEP as f64, |s| _ = new.next().map(|w| *w = s));
        }
        let power = power(&frame);
        let level = 10.0 * (power + 1e-12).log10();
        self.loudest += if level > self.loudest {
            (level - self.loudest) * RISE
        } else {
            -FORGET * FRAME as f32 / RATE as f32
        };
        self.loudest = self.loudest.max(FAINTEST);
        let seen = if level < ROOM {
            Viseme::Sil
        } else {
            self.viseme(level - self.loudest)
        };
        if seen == self.seen {
            self.shape = seen;
        }
        self.seen = seen;
        Mouth {
            viseme: self.shape,
            level: (power.sqrt() * LEVEL).min(1.0),
        }
    }

    /// The viseme of the window, `level` decibels from the voice's loudest.
    fn viseme(&self, level: f32) -> Viseme {
        if level < -32.0 {
            return Viseme::Sil;
        }
        let spectrum = spectrum(&self.window);
        let sum = |points: std::ops::Range<usize>| {
            let sound = |i: usize| 10f32.powf(spectrum[i] / 10.0) / tilt(hertz(i));
            10.0 * points.map(sound).sum::<f32>().max(1e-12).log10()
        };
        // Up to 0.5, 1.5, 3.5, 5.5 and 8 kHz.
        let [chest, low, middle, high, highest] = [sum(0..2), sum(2..6), sum(6..14), sum(14..22), sum(22..32)];
        // Hissing: no voice below, or little.
        if high.max(highest) > chest.max(low) - 2.0 {
            return if highest > high {
                Viseme::Ss
            } else if high > highest + 3.0 && level > -25.0 {
                Viseme::Ch
            } else {
                Viseme::Ff
            };
        }
        // The lips or the tongue shut off all but a murmur; with the nose open it is louder.
        if level < -15.0 {
            return Viseme::Pp;
        }
        if low.max(middle) < chest - 14.0 && level < -6.0 {
            return Viseme::Nn;
        }
        let mean = spectrum[..VOWEL].iter().sum::<f32>() / VOWEL as f32;
        let off = |vowel: &[f32; VOWEL]| {
            let differences = (spectrum.iter().zip(vowel)).map(|(s, v)| (s - mean).clamp(-RANGE, RANGE) - v);
            differences.map(|d| d * d).sum::<f32>()
        };
        let nearest = (VOWELS.iter().zip(&self.vowels)).min_by(|a, b| off(a.1).total_cmp(&off(b.1)));
        nearest.map_or(Viseme::Sil, |((viseme, _), _)| *viseme)
    }
}

/// The frequency of a point of the outline.
fn hertz(point: usize) -> f32 {
    125.0 + 250.0 * point as f32
}

/// How much power taking out the tilt leaves at `hertz`.
fn tilt(hertz: f32) -> f32 {
    1.0 + TILT * TILT - 2.0 * TILT * (TAU * hertz * STEP as f32 / RATE as f32).cos()
}

/// The outline of a vowel with these resonances, in decibels around its mean.
fn outline(resonances: [f32; 3]) -> [f32; VOWEL] {
    let [a, b, c] = resonances;
    let poles = [(a, 80.0), (b, 100.0), (c, 140.0), (3500.0, 200.0), (4500.0, 250.0)];
    let points: [f32; VOWEL] = std::array::from_fn(|i| {
        let f = hertz(i);
        let gain = |(at, wide): (f32, f32)| at.powi(4) / ((at * at - f * f).powi(2) + (wide * f).powi(2));
        poles.map(|p| 10.0 * gain(p).log10()).iter().sum()
    });
    let mean = points.iter().sum::<f32>() / VOWEL as f32;
    points.map(|p| (p - mean).clamp(-RANGE, RANGE))
}

/// The outline of the spectrum of `window` without its tilt, in decibels: that of the all-pole filter that predicts it
/// best (linear prediction, by the Levinson-Durbin recursion).
fn spectrum(window: &[f32; WINDOW]) -> [f32; POINTS] {
    let samples: [f32; WINDOW] = std::array::from_fn(|i| {
        let before = window[i.saturating_sub(1)];
        (window[i] - TILT * before) * (0.5 - 0.5 * (TAU * i as f32 / (WINDOW - 1) as f32).cos())
    });
    let alike: [f32; ORDER + 1] =
        std::array::from_fn(|lag| samples.iter().zip(&samples[lag..]).map(|(a, b)| a * b).sum());
    let mut filter = [0.0; ORDER + 1];
    filter[0] = 1.0;
    // A little white noise keeps the recursion stable whatever the signal.
    let mut error = alike[0] * 1.0001 + 1e-9;
    for i in 1..=ORDER {
        let k = -(0..i).map(|j| filter[j] * alike[i - j]).sum::<f32>() / error;
        let before = filter;
        for j in 1..=i {
            filter[j] += k * before[i - j];
        }
        error *= (1.0 - k * k).max(1e-6);
    }
    std::array::from_fn(|point| {
        let step = PI * hertz(point) / (RATE as f32 / STEP as f32 / 2.0);
        let (mut re, mut im) = (0.0, 0.0);
        for (k, a) in filter.iter().enumerate() {
            let (sin, cos) = (step * k as f32).sin_cos();
            (re, im) = (re + a * cos, im + a * sin);
        }
        10.0 * (error / (re * re + im * im).max(1e-12)).log10()
    })
}
