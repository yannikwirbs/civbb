//! One voice from its packets to the mixer (ADR 0161): jitter buffer, decoder, guard against blasts (ADR 0176), what its mouth
//! does (ADR 0172), and the source kept filled just far enough ahead of the audio callback. Runs on a thread of its own; the
//! callback only ever reads the source.

use std::time::Duration;

use crate::RATE;
use crate::level::Guard;
use crate::lips::{Lips, Mouth};
use crate::mixer::{Control, Source, Spec};
use crate::opus::{Decoder, FRAME};
use crate::playout::{FRAME_US, Playout, Step};
use crate::resample::Resampler;
use crate::spatial::Place;

/// How often [`Speaker::fill`] is to be called.
pub const WAKE: Duration = Duration::from_millis(5);
/// Frames queued on top of what one callback takes: a wake-up and 2 ms for a late one.
const AHEAD: usize = RATE as usize * 7 / 1000;
/// The largest callback the source is kept filled for, in frames: 80 ms.
const CALLBACK: usize = RATE as usize * 80 / 1000;

/// A speaker heard.
pub struct Speaker {
    playout: Playout,
    decoder: Decoder,
    guard: Guard,
    resampler: Resampler,
    source: Source,
    lips: Lips,
    mouth: Mouth,
    /// What goes to the source next.
    samples: Vec<f32>,
}

fn micros(frames: usize) -> i64 {
    frames as i64 * 1_000_000 / i64::from(RATE)
}

impl Speaker {
    /// A speaker with a source of its own, or `None` while the mixer takes no more.
    pub fn new(control: &mut Control) -> Option<Speaker> {
        let spec = Spec {
            stereo: false,
            normalise: true,
            spatial: 1.0,
            // What is kept queued, as much silence before a frame, and the frame.
            capacity: 2 * (CALLBACK + AHEAD) + 2 * FRAME,
        };
        Some(Speaker {
            playout: Playout::default(),
            decoder: Decoder::default(),
            guard: Guard::default(),
            resampler: Resampler::new(1.0),
            source: control.add(spec, 1.0)?,
            lips: Lips::default(),
            mouth: Mouth::REST,
            samples: Vec::with_capacity(spec.capacity),
        })
    }

    /// Takes its `seq`th packet, recorded from server time `time` on, that arrived at `arrival` (microseconds).
    pub fn push(&mut self, seq: u16, time: i64, arrival: i64, packet: Vec<u8>) {
        self.playout.push(seq, time, arrival, packet);
    }

    /// Says where it is heard from; it is silent until then.
    pub fn place(&self, place: Place) {
        self.source.place(place);
    }

    /// Sets how loud the listener wants it, 0 (muted) to [`crate::mixer::MAX_GAIN`], on top of the place's gain.
    pub fn set_gain(&self, gain: f32) {
        self.source.set_gain(gain);
    }

    /// What its mouth does in the frame queued last, whatever its gain; at rest once all is played.
    pub fn mouth(&self) -> Mouth {
        self.mouth
    }

    /// Queues what is due at server time `now` for a mixer whose callbacks take `callback` frames.
    pub fn fill(&mut self, now: i64, callback: usize) {
        let ahead = callback.min(CALLBACK) + AHEAD;
        loop {
            let queued = self.source.queued();
            if queued >= ahead {
                return;
            }
            let last = self.playout.playing();
            let (packet, after, speed) = match self.playout.next(now + micros(queued), micros(ahead)) {
                Step::Wait => {
                    if queued == 0 {
                        self.mouth = Mouth::REST;
                    }
                    return;
                }
                Step::Conceal => (None, 0, 1.0),
                Step::Play { data, after, speed } => (Some(data), after, speed),
            };
            self.samples.clear();
            (self.samples).resize((after * i64::from(RATE) / 1_000_000) as usize, 0.0);
            let mut frame = [0.0; FRAME];
            let decoded = self.decoder.decode(packet.as_deref(), &mut frame);
            // Packets can also be missing without a frame made up for them: after many lost, or skipped to catch up.
            let passed = last.zip(self.playout.playing()).map_or(0, |(last, now)| now - last);
            if !decoded || passed > FRAME_US * 3 / 2 {
                self.guard.unsettle();
            }
            self.guard.process(&mut frame);
            self.mouth = self.lips.read(&frame);
            for s in frame {
                self.resampler.push(s, speed, |s| self.samples.push(s));
            }
            self.source.push(&self.samples);
        }
    }
}
