//! The mixer (ADR 0158): [`Mixer::render`] runs in the audio callback and never allocates, frees, locks or waits;
//! [`Control`] and each [`Source`] reach it from other threads through wait-free rings.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::level::{Limiter, Normaliser};
use crate::spatial::{Ears, Place, Placed, Spatial};
use crate::{CHANNELS, RATE};

/// Sources mixed at once.
pub const SOURCES: usize = 64;
/// The highest gain a source can have (12 dB).
pub const MAX_GAIN: f32 = 4.0;
/// Frames mixed at a time; gains move over one block.
pub(crate) const BLOCK: usize = 480;
/// Frames of what was played that wait for [`Control::played`] at most; further ones are lost to it.
const PLAYED: usize = RATE as usize / 2;
/// Samples are cut to this before anything else sees them, so that no sum or square overflows.
const LOUDEST: f32 = 16.0;

/// What a source is.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Interleaved left and right, or one channel heard on both sides.
    pub stereo: bool,
    /// A voice: brought to one loudness before its gain (design doc §13, loudness protection).
    pub normalise: bool,
    /// How far it is heard from its [`Place`]: 0 not at all, left and right as they are; 1 wholly. Above 0 it is silent
    /// until it has a place, and left and right are mixed to one.
    pub spatial: f32,
    /// Frames its ring holds.
    pub capacity: usize,
}

/// The writing end of one source. Dropped, the mixer plays what is in the ring, then forgets the source.
pub struct Source {
    samples: Producer<f32>,
    channels: usize,
    gain: Arc<AtomicU32>,
    place: Placed,
}

impl Source {
    /// Queues as many whole frames of `samples` as fit; returns how many frames that were.
    pub fn push(&mut self, samples: &[f32]) -> usize {
        let frames = (samples.len() / self.channels).min(self.room());
        let (pushed, _) = self.samples.push_partial_slice(&samples[..frames * self.channels]);
        pushed.len() / self.channels
    }

    /// Frames that fit now.
    pub fn room(&self) -> usize {
        self.samples.slots() / self.channels
    }

    /// Frames queued and not mixed yet.
    pub fn queued(&self) -> usize {
        self.samples.buffer().capacity() / self.channels - self.room()
    }

    /// Sets the gain, 0 to [`MAX_GAIN`]; heard as a ramp over the next 10 ms.
    pub fn set_gain(&self, gain: f32) {
        store(&self.gain, gain, MAX_GAIN);
    }

    /// Says where it is heard from, if [`Spec::spatial`]; it moves there over 10 ms. Any thread, never waits.
    pub fn place(&self, place: Place) {
        self.place.set(place);
    }
}

/// Stores a factor within 0 and `most` for the callback; one that is not finite is silence.
fn store(to: &AtomicU32, factor: f32, most: f32) {
    let factor = if factor.is_finite() {
        factor.clamp(0.0, most)
    } else {
        0.0
    };
    to.store(factor.to_bits(), Ordering::Relaxed);
}

/// A source on the mixer's side.
struct Slot {
    samples: Consumer<f32>,
    channels: usize,
    gain: Arc<AtomicU32>,
    /// The gain at the end of the last block.
    reached: f32,
    normaliser: Option<Normaliser>,
    spatial: Option<Box<Spatial>>,
}

/// Adds sources; frees what the mixer is done with. Its clones add to the same mixer, from any thread but the callback's.
#[derive(Clone)]
pub struct Control {
    ends: Arc<Mutex<Ends>>,
    callback: Arc<AtomicU32>,
    volume: Arc<AtomicU32>,
    played: Arc<Mutex<Consumer<f32>>>,
    device: Arc<AtomicU32>,
}

struct Ends {
    added: Producer<Slot>,
    done: Consumer<Slot>,
}

impl Control {
    /// Frames the last callback took at once; 0 before the first.
    pub fn callback(&self) -> usize {
        self.callback.load(Ordering::Relaxed) as usize
    }

    /// How many devices the mixer has played on so far.
    pub fn device(&self) -> u32 {
        self.device.load(Ordering::Relaxed)
    }

    /// Appends to `samples` what [`Mixer::render`] gave since the last call of any clone, left and right in one, as the echo
    /// canceller needs it ([`crate::process`]).
    pub fn played(&self, samples: &mut Vec<f32>) {
        // The callback never takes this lock.
        let mut played = self.played.lock().unwrap_or_else(PoisonError::into_inner);
        samples.extend(std::iter::from_fn(|| played.pop().ok()));
    }

    /// Sets the volume of everything, 0 to 1, ahead of the limiter; heard as a ramp over the next 10 ms.
    pub fn set_volume(&self, volume: f32) {
        store(&self.volume, volume, 1.0);
    }

    /// A new source at `gain`, or `None` while [`SOURCES`] others wait for the mixer to take them. With as many playing,
    /// it is heard once one of them ends.
    pub fn add(&mut self, spec: Spec, gain: f32) -> Option<Source> {
        let channels = if spec.stereo { CHANNELS } else { 1 };
        let (samples, consumer) = RingBuffer::new(spec.capacity * channels);
        let source = Source {
            samples,
            channels,
            gain: Arc::default(),
            place: Placed::default(),
        };
        source.set_gain(gain);
        let slot = Slot {
            samples: consumer,
            channels,
            reached: f32::from_bits(source.gain.load(Ordering::Relaxed)),
            gain: source.gain.clone(),
            normaliser: spec.normalise.then(Normaliser::default),
            spatial: (spec.spatial > 0.0).then(|| Box::new(Spatial::new(&source.place, spec.spatial.min(1.0)))),
        };
        // The callback never takes this lock.
        let mut ends = self.ends.lock().unwrap_or_else(PoisonError::into_inner);
        while ends.done.pop().is_ok() {}
        ends.added.push(slot).ok()?;
        Some(source)
    }
}

/// Sums the sources; the audio callback owns it.
pub struct Mixer {
    added: Consumer<Slot>,
    done: Producer<Slot>,
    /// At most [`SOURCES`], which it has room for from the start.
    slots: Vec<Slot>,
    limiter: Limiter,
    ears: Ears,
    volume: Arc<AtomicU32>,
    /// The volume at the end of the last block.
    reached: f32,
    /// Frames of the last [`Mixer::render`].
    callback: Arc<AtomicU32>,
    played: Producer<f32>,
    device: Arc<AtomicU32>,
}

/// A mixer and the handle that adds sources to it.
pub fn mixer() -> (Control, Mixer) {
    let (added, take) = RingBuffer::new(SOURCES);
    let (give, done) = RingBuffer::new(SOURCES);
    let (played, listen) = RingBuffer::new(PLAYED);
    let device = Arc::<AtomicU32>::default();
    let callback = Arc::<AtomicU32>::default();
    let volume = Arc::new(AtomicU32::new(1.0f32.to_bits()));
    let mixer = Mixer {
        added: take,
        done: give,
        slots: Vec::with_capacity(SOURCES),
        limiter: Limiter::default(),
        ears: Ears::default(),
        volume: volume.clone(),
        reached: 1.0,
        callback: callback.clone(),
        played,
        device: device.clone(),
    };
    let ends = Arc::new(Mutex::new(Ends { added, done }));
    let control = Control {
        ends,
        callback,
        volume,
        played: Arc::new(Mutex::new(listen)),
        device,
    };
    (control, mixer)
}

impl Mixer {
    /// Says that another device plays what is rendered from now on ([`Control::device`]).
    pub fn set_device(&mut self) {
        self.device.fetch_add(1, Ordering::Relaxed);
    }

    /// Fills `out`, interleaved stereo, with the next frames of the sum, limited. A source that has too few queued is
    /// silent for the rest.
    pub fn render(&mut self, out: &mut [f32]) {
        self.callback.store((out.len() / CHANNELS) as u32, Ordering::Relaxed);
        while self.slots.len() < SOURCES
            && let Ok(slot) = self.added.pop()
        {
            self.slots.push(slot);
        }
        out.fill(0.0);
        for block in out.chunks_mut(BLOCK * CHANNELS) {
            for slot in &mut self.slots {
                slot.add_to(block, &self.ears);
            }
            let from = self.reached;
            self.reached = f32::from_bits(self.volume.load(Ordering::Relaxed));
            if (from, self.reached) != (1.0, 1.0) {
                let frames = block.as_chunks_mut::<CHANNELS>().0;
                let step = (self.reached - from) / frames.len() as f32;
                for (i, frame) in frames.iter_mut().enumerate() {
                    *frame = frame.map(|s| s * (from + step * (i + 1) as f32));
                }
            }
            self.limiter.process(block);
            // All or nothing: a hole at a random place would shift what follows.
            if self.played.slots() >= block.len() / CHANNELS {
                for [left, right] in block.as_chunks::<CHANNELS>().0 {
                    let _ = self.played.push((left + right) / 2.0);
                }
            }
        }
        let mut i = 0;
        while i < self.slots.len() {
            // In this order: once the writing end is gone, empty stays empty.
            let slot = &self.slots[i];
            let ended = slot.samples.is_abandoned()
                && slot.samples.is_empty()
                && slot.spatial.as_ref().is_none_or(|s| s.quiet());
            if ended && !self.done.is_full() {
                // Freed by `Control`, never here.
                let _ = self.done.push(self.slots.swap_remove(i));
            } else {
                i += 1;
            }
        }
    }

    /// Sources it mixes.
    pub fn sources(&self) -> usize {
        self.slots.len()
    }
}

impl Slot {
    /// Adds the next frames to `block`, at most [`BLOCK`] stereo ones.
    fn add_to(&mut self, block: &mut [f32], ears: &Ears) {
        let frames = block.len() / CHANNELS;
        let mut buffer = [0.0f32; BLOCK * CHANNELS];
        let whole = (self.samples.slots() / self.channels).min(frames) * self.channels;
        let samples = &mut buffer[..whole];
        let _ = self.samples.pop_partial_slice(samples);
        for s in samples.iter_mut() {
            *s = if s.is_finite() { s.clamp(-LOUDEST, LOUDEST) } else { 0.0 };
        }
        if let Some(n) = &mut self.normaliser {
            n.process(samples, self.channels);
        }
        let mut heard = [[0.0; CHANNELS]; BLOCK];
        let heard = &mut heard[..frames];
        match &mut self.spatial {
            Some(spatial) => {
                let count = samples.len() / self.channels;
                if self.channels == CHANNELS {
                    for i in 0..count {
                        samples[i] = (samples[2 * i] + samples[2 * i + 1]) / 2.0;
                    }
                }
                spatial.process(ears, &samples[..count], heard);
            }
            None => {
                for (heard, frame) in heard.iter_mut().zip(samples.chunks_exact(self.channels)) {
                    *heard = [frame[0], frame[self.channels - 1]];
                }
            }
        }
        let from = self.reached;
        self.reached = f32::from_bits(self.gain.load(Ordering::Relaxed));
        let step = (self.reached - from) / frames as f32;
        let (outs, _) = block.as_chunks_mut::<CHANNELS>();
        for (i, (out, frame)) in outs.iter_mut().zip(heard).enumerate() {
            let gain = from + step * (i + 1) as f32;
            out[0] += frame[0] * gain;
            out[1] += frame[1] * gain;
        }
    }
}
