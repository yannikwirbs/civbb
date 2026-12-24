//! What a microphone gives, cut into frames for Opus (ADR 0161): one channel at 48 kHz, each frame with the time it was
//! recorded at. The writing end runs in the device's callback: it allocates only when the device changes and never waits.

use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::RATE;
use crate::opus::FRAME;
use crate::resample::Resampler;

/// Frames waiting for the encoder at most; further ones are lost.
const WAITING: usize = 8;

/// 20 ms of sound.
pub struct Captured {
    /// When its first sample was recorded.
    pub at: Instant,
    /// The samples.
    pub samples: [f32; FRAME],
    /// How many devices were opened up to the one it is from.
    pub device: u32,
}

/// The writing end.
pub struct Framer {
    channels: usize,
    /// Input samples per output sample, and what converts them if they differ.
    step: f64,
    resampler: Option<Resampler>,
    at: Instant,
    samples: [f32; FRAME],
    filled: usize,
    device: u32,
    out: Producer<Captured>,
}

/// Where the frames arrive.
pub struct Frames(Consumer<Captured>);

impl Frames {
    /// The oldest frame waiting.
    pub fn pop(&mut self) -> Option<Captured> {
        self.0.pop().ok()
    }
}

/// A framer for one channel at 48 kHz and where its frames arrive.
pub fn frames() -> (Framer, Frames) {
    let (out, frames) = RingBuffer::new(WAITING);
    let framer = Framer {
        channels: 1,
        step: 1.0,
        resampler: None,
        at: Instant::now(),
        samples: [0.0; FRAME],
        filled: 0,
        device: 0,
        out,
    };
    (framer, Frames(frames))
}

impl Framer {
    /// Starts again with what a device records: `channels` interleaved at `rate` a second.
    pub fn set_format(&mut self, channels: u16, rate: u32) {
        self.channels = usize::from(channels.max(1));
        self.step = f64::from(rate.max(1)) / f64::from(RATE);
        self.resampler = (rate != RATE).then(|| Resampler::new(self.step));
        self.filled = 0;
        self.device += 1;
    }

    /// Takes interleaved samples, the first of them recorded at `at`.
    pub fn push(&mut self, interleaved: &[f32], at: Instant) {
        let mut done = 0u32;
        let (samples, filled, start, out) = (&mut self.samples, &mut self.filled, &mut self.at, &mut self.out);
        let device = self.device;
        let mut add = |s: f32| {
            if *filled == 0 {
                *start = at + Duration::from_secs(done.into()) / RATE;
            }
            done += 1;
            samples[*filled] = s;
            *filled += 1;
            if *filled == FRAME {
                *filled = 0;
                let _ = out.push(Captured {
                    at: *start,
                    samples: *samples,
                    device,
                });
            }
        };
        for frame in interleaved.chunks_exact(self.channels) {
            let s = frame.iter().sum::<f32>() / self.channels as f32;
            match &mut self.resampler {
                Some(r) => r.push(s, self.step, &mut add),
                None => add(s),
            }
        }
    }
}
