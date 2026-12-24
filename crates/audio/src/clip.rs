//! Clips (ADR 0169): their Opus packets as they came, decoded packet by packet while they play, and never louder than a
//! voice. Runs on a thread of its own; the callback only ever reads the source.

use std::sync::Arc;

use crate::RATE;
use crate::level::TARGET;
use crate::mixer::{Control, Source, Spec};
use crate::opus::{Decoder, FRAME, power};
use crate::resample::Resampler;
use crate::spatial::Place;

/// Frames kept queued on top of what one callback takes: 40 ms, for a thread that wakes every 10 ms and may be late.
const AHEAD: usize = RATE as usize * 40 / 1000;
/// The largest callback a source is kept filled for, in frames: 80 ms.
const CALLBACK: usize = RATE as usize * 80 / 1000;
/// The speeds a clip plays at; others count as the nearest of these.
pub const SPEEDS: [f32; 2] = [1.0 / 16.0, 3.0];
/// Packets decoded per [`Player::fill`] at most, whatever the clip: twice what the highest speed needs every 10 ms.
const PACKETS: usize = 4;
/// Packets decoded before a place in the middle of a clip, so that the codec has settled there: 80 ms.
const SETTLE: usize = 4;
/// Zeros that push the last sample of a clip through the resampler.
const FLUSH: usize = 16;
/// How much of the way back to full loudness a packet goes: 63 % in 2 s, as a voice's normaliser.
const UP: f32 = 0.01;

/// A clip's packets, each a 20 ms frame. They are untrusted: any bytes play as something.
pub struct Clip {
    channels: usize,
    /// Decoded frames before the first of the clip.
    skip: usize,
    samples: usize,
    packets: Vec<u8>,
    /// Where each packet ends in `packets`.
    ends: Vec<u32>,
}

impl Clip {
    /// A clip of `samples` frames that follow the first `skip` decoded ones, with 1 or 2 `channels`.
    pub fn new<'a>(channels: u8, skip: u16, samples: u32, packets: impl Iterator<Item = &'a [u8]>) -> Clip {
        let (mut bytes, mut ends) = (Vec::new(), Vec::new());
        for packet in packets {
            bytes.extend_from_slice(packet);
            ends.push(bytes.len() as u32);
        }
        bytes.shrink_to_fit();
        ends.shrink_to_fit();
        Clip {
            channels: usize::from(channels.clamp(1, 2)),
            skip: skip.into(),
            samples: samples as usize,
            packets: bytes,
            ends,
        }
    }

    /// Its length in frames.
    pub fn samples(&self) -> usize {
        self.samples
    }

    /// The memory it takes, in bytes.
    pub fn bytes(&self) -> usize {
        self.packets.capacity() + self.ends.capacity() * size_of::<u32>()
    }

    fn packet(&self, i: usize) -> Option<&[u8]> {
        let end = *self.ends.get(i)? as usize;
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        self.packets.get(start..end)
    }
}

/// How a clip sounds; all of it may change while it plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    /// Starts over at the clip's end, without a gap.
    pub looping: bool,
    /// Playback speed, within [`SPEEDS`]; the next packet decoded glides to it.
    pub speed: f32,
    /// 0 to [`crate::mixer::MAX_GAIN`], on top of the clip's own loudness, which is at most a voice's.
    pub gain: f32,
    /// Where it is heard from, if it is.
    pub place: Place,
}

fn speed(sound: Sound) -> f64 {
    let [low, high] = SPEEDS;
    sound.speed.clamp(low, high).into()
}

/// Decoded frames and the gain that makes them as loud as a voice, if they are louder.
struct Chunk {
    samples: Vec<f32>,
    gain: f32,
}

/// One clip playing on a source of its own.
pub struct Player {
    clip: Arc<Clip>,
    decoder: Decoder,
    /// The packet decoded next.
    next: usize,
    /// Decoded frames before this one are not heard, this time through the clip.
    from: usize,
    /// Decoded one ahead, so that the loudness is down before a loud packet starts.
    held: Option<Chunk>,
    /// The loudness gain at the end of what was queued; `None` before the first sound.
    gain: Option<f32>,
    /// The source got its first frames.
    started: bool,
    /// No packet is left.
    ended: bool,
    resamplers: Vec<Resampler>,
    /// What the source had no room for.
    waiting: Vec<f32>,
    /// The speed at the end of what was queued.
    speed: f64,
    sound: Sound,
    source: Source,
}

impl Player {
    /// Plays `clip` from its frame `at`, `spatial` as in [`Spec::spatial`]; `None` while the mixer takes no more. Further in
    /// than the beginning it is silent until a [`Player::set`] fades it in.
    pub fn new(control: &mut Control, clip: Arc<Clip>, at: usize, spatial: f32, sound: Sound) -> Option<Player> {
        let spec = Spec {
            stereo: clip.channels == 2,
            normalise: false,
            spatial,
            capacity: CALLBACK + AHEAD + FRAME,
        };
        let source = control.add(spec, if at == 0 { sound.gain } else { 0.0 })?;
        source.place(sound.place);
        let from = clip.skip + at.min(clip.samples);
        Some(Player {
            decoder: Decoder::new(clip.channels),
            next: if at == 0 {
                0
            } else {
                (from / FRAME).saturating_sub(SETTLE)
            },
            from,
            held: None,
            gain: None,
            started: false,
            ended: false,
            resamplers: (0..clip.channels).map(|_| Resampler::new(speed(sound))).collect(),
            waiting: Vec::new(),
            speed: speed(sound),
            sound,
            source,
            clip,
        })
    }

    /// Changes how it sounds from now on.
    pub fn set(&mut self, sound: Sound) {
        // Until then a clip that starts in its middle waits at gain 0, to be faded in.
        if self.started {
            self.source.set_gain(sound.gain);
        }
        self.source.place(sound.place);
        self.sound = sound;
    }

    /// Queues what a mixer whose callbacks take `callback` frames needs until the next call. Returns false once all of the
    /// clip is queued: dropped, it plays out.
    pub fn fill(&mut self, callback: usize) -> bool {
        let ahead = callback.min(CALLBACK) + AHEAD;
        for _ in 0..PACKETS {
            let queued = self.source.push(&self.waiting);
            self.waiting.drain(..queued * self.clip.channels);
            self.started |= queued > 0;
            if !self.waiting.is_empty() || self.source.queued() >= ahead {
                return true;
            }
            let next = self.decode();
            match (std::mem::replace(&mut self.held, next), &self.held) {
                (Some(now), next) => {
                    let next = next.as_ref().map_or(1.0, |c| c.gain);
                    self.queue(now, next);
                }
                (None, None) => return false,
                (None, Some(_)) => {}
            }
        }
        true
    }

    /// Ends it but for what is queued: its source, on which a gain of 0 fades that out within a callback.
    pub fn into_source(self) -> Source {
        self.source
    }

    /// What the next packet gives, `None` after the last. A loop starts over with a fresh codec, so each time through
    /// sounds like the first.
    fn decode(&mut self) -> Option<Chunk> {
        let clip = &*self.clip;
        let end = clip.skip + clip.samples;
        if self.next * FRAME >= end && self.sound.looping && !self.ended && clip.samples > 0 {
            (self.next, self.from) = (0, clip.skip);
            self.decoder = Decoder::new(clip.channels);
        }
        let packet = clip
            .packet(self.next)
            .filter(|_| self.next * FRAME < end && !self.ended);
        if packet.is_none() {
            self.ended = true;
            return None;
        }
        let mut samples = vec![0.0; FRAME * clip.channels];
        self.decoder.decode(packet, &mut samples);
        let start = self.next * FRAME;
        self.next += 1;
        let [first, last] = [self.from, end].map(|at| at.clamp(start, start + FRAME) - start);
        samples.truncate(last * clip.channels);
        samples.drain(..first * clip.channels);
        let loud = power(&samples).sqrt();
        Some(Chunk {
            samples,
            gain: if loud > TARGET { TARGET / loud } else { 1.0 },
        })
    }

    /// Resamples `chunk` into `waiting`; `next` is the gain the chunk after it needs.
    fn queue(&mut self, mut chunk: Chunk, next: f32) {
        let channels = self.clip.channels;
        let frames = chunk.samples.len() / channels;
        if frames > 0 {
            let from = self.gain.unwrap_or(chunk.gain).min(chunk.gain);
            let to = (from + (1.0 - from) * UP).min(chunk.gain).min(next);
            for (i, frame) in chunk.samples.chunks_exact_mut(channels).enumerate() {
                let gain = from + (to - from) * (i + 1) as f32 / frames as f32;
                frame.iter_mut().for_each(|s| *s *= gain);
            }
            self.gain = Some(to);
        }
        if self.ended {
            chunk.samples.resize((frames + FLUSH) * channels, 0.0);
        }
        // Each channel in turn, into its place in the frames both make.
        let (from, to) = (self.speed, speed(self.sound));
        let glide = (to - from) / (chunk.samples.len() / channels).max(1) as f64;
        self.speed = to;
        for (c, resampler) in self.resamplers.iter_mut().enumerate() {
            resampler.retune(to);
            let mut at = c;
            for (i, frame) in chunk.samples.chunks_exact(channels).enumerate() {
                resampler.push(frame[c], from + glide * (i + 1) as f64, |s| {
                    if at >= self.waiting.len() {
                        self.waiting.resize(at - c + channels, 0.0);
                    }
                    self.waiting[at] = s;
                    at += channels;
                });
            }
        }
    }
}
