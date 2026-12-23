//! Where a source is heard from (design doc §13, ADR 0165): each ear's response to its direction, measured on a dummy head,
//! as one filter per ear, and how a sound fades with distance.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::CHANNELS;
use crate::ear::{RISE, TAPS, TURN, between, delay};
use crate::mixer::{BLOCK, MAX_GAIN};

/// Samples added to every delay so that the nearer ear's is not negative.
const EARLY: f32 = 13.0;
/// Samples of an ear's filter: the response, the longest delay and the fractional shift.
const LENGTH: usize = 136;
/// Frames over which a source moves to a new place: 10 ms.
const FADE: usize = 480;
/// Samples filtered at once.
const LANES: usize = 16;

/// Where the listener hears a source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Towards the source from the listener's head, of any length: right, up, back. Zero is straight ahead.
    pub towards: [f32; 3],
    /// What distance leaves of it, 0 to [`MAX_GAIN`]; on top of the source's own gain.
    pub gain: f32,
}

impl Place {
    /// In one word, so that the callback never sees half of a change: 16 bits each for the direction and the gain.
    fn pack(self) -> u64 {
        let length = self.towards.iter().map(|x| x * x).sum::<f32>().sqrt();
        // What is not finite becomes 0.
        let [x, y, z] = self.towards.map(|x| u64::from((x / length * 32767.0) as i16 as u16));
        let gain = (self.gain / MAX_GAIN * 65535.0).round() as u16;
        x | y << 16 | z << 32 | u64::from(gain) << 48
    }

    fn unpack(bits: u64) -> Place {
        let v = [0, 16, 32].map(|shift| f32::from((bits >> shift) as u16 as i16));
        let length = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        Place {
            towards: if length > 0.0 {
                v.map(|x| x / length)
            } else {
                [0.0, 0.0, -1.0]
            },
            gain: (bits >> 48) as f32 / 65535.0 * MAX_GAIN,
        }
    }
}

/// How sound fades with distance: as the inverse of it, and to nothing where it ends, without a step there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falloff {
    /// Metres up to which it is heard at full loudness.
    pub near: f32,
    /// Metres from which it is not heard.
    pub far: f32,
}

impl Default for Falloff {
    /// A voice in a world that sets nothing else: down 8 dB at 5 m, 14 at 10 m, 24 at 18 m, silent at 25 m, the farthest a
    /// node forwards voices (ADR 0159).
    fn default() -> Self {
        Falloff { near: 2.0, far: 25.0 }
    }
}

impl Falloff {
    /// What is left of a sound at `distance` metres, 0 to 1.
    pub fn gain(self, distance: f32) -> f32 {
        let end = 1.0 - (distance / self.far).powi(4);
        // Also false when something is not a number.
        if end > 0.0 {
            self.near / distance.max(self.near) * end * end
        } else {
            0.0
        }
    }
}

/// The left ear's responses by height and turn; the right ear's are their mirror image.
pub(crate) struct Ears(Box<[[f32; TAPS]]>);

impl Default for Ears {
    fn default() -> Self {
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/ears.bin"));
        let samples: Vec<f32> = (bytes.as_chunks().0.iter()).map(|&b| f32::from_le_bytes(b)).collect();
        let responses = samples.as_chunks().0;
        assert_eq!(responses.len(), RISE * TURN);
        Ears(responses.into())
    }
}

/// The filter of each ear.
type Pair = [[f32; LENGTH]; CHANNELS];

impl Ears {
    fn filters(&self, place: Place, blend: f32) -> Pair {
        let [x, y, z] = place.towards;
        [x, -x].map(|x| self.filter([x, y, z], place.gain, blend))
    }

    /// The left ear's filter for sound from `towards`, of length 1, between the four tabled directions around it. Below 1,
    /// `blend` leaves that much of the ear's response and of its delay, and lets the rest of the sound through as it is.
    fn filter(&self, [x, y, z]: [f32; 3], gain: f32, blend: f32) -> [f32; LENGTH] {
        let mut filter = [0.0; LENGTH];
        if gain == 0.0 {
            return filter;
        }
        let rise = (y.clamp(-1.0, 1.0).asin().to_degrees() + 90.0) / 180.0 * (RISE - 1) as f32;
        let turn = (-x).atan2(-z).to_degrees().rem_euclid(360.0) / 360.0 * TURN as f32;
        let (row, column) = ((rise as usize).min(RISE - 2), turn as usize);
        let (up, on) = (rise - row as f32, turn.fract());
        let mut response = [0.0; TAPS];
        for (row, column, share) in [
            (row, column, (1.0 - up) * (1.0 - on)),
            (row, column + 1, (1.0 - up) * on),
            (row + 1, column, up * (1.0 - on)),
            (row + 1, column + 1, up * on),
        ] {
            for (r, t) in response.iter_mut().zip(&self.0[row * TURN + column % TURN]) {
                *r += t * share * gain;
            }
        }
        if blend < 1.0 {
            // At the response's peak, so that the two do not cancel each other.
            let peak = (0..TAPS).max_by(|&a, &b| response[a].abs().total_cmp(&response[b].abs()));
            response.iter_mut().for_each(|r| *r *= blend);
            response[peak.unwrap_or(0)] += (1.0 - blend) * gain;
        }
        let late = EARLY + delay(-x * blend);
        for (k, share) in between(late.fract()).into_iter().enumerate() {
            for (f, r) in filter[late as usize + k..].iter_mut().zip(&response) {
                *f += r * share;
            }
        }
        filter
    }
}

/// A source's place in the mixer: turns one channel into what each ear hears.
pub(crate) struct Spatial {
    place: Arc<AtomicU64>,
    /// [`crate::mixer::Spec::spatial`].
    blend: f32,
    /// The place `after` is for.
    held: u64,
    /// The filters heard, and those faded to while `faded` is under [`FADE`]; else both are the same.
    before: Pair,
    after: Pair,
    faded: usize,
    /// The last samples heard, before the next block.
    past: [f32; LENGTH - 1],
    /// Frames since something was played; from [`LENGTH`] on `past` is silence.
    silent: usize,
}

/// Where the producer writes a [`Place`]. Until then the source is silent.
#[derive(Clone, Default)]
pub(crate) struct Placed(Arc<AtomicU64>);

impl Placed {
    pub(crate) fn set(&self, place: Place) {
        self.0.store(place.pack(), Ordering::Relaxed);
    }
}

impl Spatial {
    pub(crate) fn new(place: &Placed, blend: f32) -> Self {
        Spatial {
            place: place.0.clone(),
            blend,
            held: 0,
            before: [[0.0; LENGTH]; CHANNELS],
            after: [[0.0; LENGTH]; CHANNELS],
            faded: FADE,
            past: [0.0; LENGTH - 1],
            silent: LENGTH,
        }
    }

    /// Whether all it was given has been heard.
    pub(crate) fn quiet(&self) -> bool {
        self.silent >= LENGTH
    }

    /// Writes to `out` what each ear hears of the next frames, of which `samples` holds the first and the rest are silent.
    pub(crate) fn process(&mut self, ears: &Ears, samples: &[f32], out: &mut [[f32; CHANNELS]]) {
        out.fill([0.0; CHANNELS]);
        let quiet = self.quiet();
        if samples.is_empty() {
            self.silent = (self.silent + out.len()).min(LENGTH);
            if quiet {
                return;
            }
        } else {
            self.silent = (out.len() - samples.len()).min(LENGTH);
        }
        let mut sound = [0.0; LENGTH - 1 + BLOCK + LANES];
        sound[..LENGTH - 1].copy_from_slice(&self.past);
        sound[LENGTH - 1..][..samples.len()].copy_from_slice(samples);
        let mut at = 0;
        while at < out.len() {
            if quiet || self.faded == FADE {
                let place = self.place.load(Ordering::Relaxed);
                if place != self.held {
                    (self.held, self.faded) = (place, 0);
                    self.after = ears.filters(Place::unpack(place), self.blend);
                }
                if quiet && at == 0 {
                    // Nothing sounds that could jump.
                    (self.before, self.faded) = (self.after, FADE);
                }
            }
            let fading = self.faded < FADE;
            let frames = (out.len() - at).min(if fading { FADE - self.faded } else { BLOCK });
            let (part, sound) = (&mut out[at..at + frames], &sound[at..]);
            for ear in 0..CHANNELS {
                let (mut before, mut after) = ([0.0; BLOCK], [0.0; BLOCK]);
                convolve(&self.before[ear], sound, &mut before[..frames]);
                if fading {
                    convolve(&self.after[ear], sound, &mut after[..frames]);
                }
                for (i, frame) in part.iter_mut().enumerate() {
                    frame[ear] = before[i];
                    if fading {
                        frame[ear] += (after[i] - before[i]) * (self.faded + i + 1) as f32 / FADE as f32;
                    }
                }
            }
            if fading {
                self.faded += frames;
                if self.faded == FADE {
                    self.before = self.after;
                }
            }
            at += frames;
        }
        self.past.copy_from_slice(&sound[out.len()..][..LENGTH - 1]);
    }
}

/// `sound` through `filter`; it starts `LENGTH - 1` samples before the first of `out` and goes on [`LANES`] past the last.
fn convolve(filter: &[f32; LENGTH], sound: &[f32], out: &mut [f32]) {
    for (i, out) in out.chunks_mut(LANES).enumerate() {
        let mut sums = [0.0f32; LANES];
        // Forwards through the sound, so backwards through the filter.
        for (tap, sound) in filter.iter().rev().zip(sound[i * LANES..].windows(LANES)) {
            for (sum, s) in sums.iter_mut().zip(sound) {
                *sum += tap * s;
            }
        }
        out.copy_from_slice(&sums[..out.len()]);
    }
}
