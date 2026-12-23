//! The jitter buffer of one speaker (ADR 0161): holds its packets until their time on the server clock plus a delay that
//! follows how late they arrive, tells lost packets from pauses, and says how fast to play so that the delay is kept.

use std::collections::VecDeque;

/// Microseconds of one frame.
pub const FRAME_US: i64 = 20_000;
/// Added to the measured need, in microseconds.
const MARGIN: i64 = 5_000;
/// The longest delay, in microseconds.
pub const MAX_DELAY: i64 = 500_000;
/// Arrivals the delay is taken from: about 2.5 s of talking.
const NEEDS: usize = 128;
/// The share of packets that arrive in time for the delay.
const QUANTILE: f64 = 0.97;
/// Packets held at most.
const PACKETS: usize = 64;
/// Packets whose time is further than this from their arrival are dropped, in microseconds.
const STRAY: i64 = 2_000_000;
/// Frames concealed at most before the voice is taken to have paused.
const CONCEALED: i64 = 3;
/// How much faster or slower than recorded a voice is played at most.
const BEND: f64 = 0.01;
/// The delay may be off by this much, in microseconds, without bending the speed.
const SLACK: f64 = 2_000.0;
/// A delay longer than needed by this much is cut by skipping packets, in microseconds.
const EXCESS: i64 = 100_000;

/// One packet of a speaker.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Packet {
    seq: u16,
    time: i64,
    data: Vec<u8>,
}

/// What to play next.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Nothing yet.
    Wait,
    /// A frame that is missing.
    Conceal,
    /// This packet, `after` microseconds of silence, at `speed` times the recorded one.
    Play {
        /// The Opus packet.
        data: Vec<u8>,
        /// Silence before it.
        after: i64,
        /// Input samples per output sample.
        speed: f64,
    },
}

/// The jitter buffer. Times are microseconds of the server clock.
#[derive(Debug, Default)]
pub struct Playout {
    /// By time, all later than `last`.
    packets: VecDeque<Packet>,
    /// How long after its first sample each packet arrived.
    needs: VecDeque<i64>,
    /// Count and time of the packet played last.
    last: Option<(u16, i64)>,
    /// Frames concealed since.
    concealed: i64,
    talking: bool,
    /// How much longer than its target the delay is, smoothed.
    late: f64,
}

impl Playout {
    /// Takes the speaker's `seq`th packet, recorded from `time` on, that arrived at `arrival`.
    pub fn push(&mut self, seq: u16, time: i64, arrival: i64, data: Vec<u8>) {
        if (arrival - time).abs() > STRAY {
            return;
        }
        if self.needs.len() == NEEDS {
            self.needs.pop_front();
        }
        self.needs.push_back(arrival - time);
        if self.last.is_some_and(|(_, last)| time <= last) {
            return;
        }
        if let Err(at) = self.packets.binary_search_by_key(&time, |p| p.time) {
            self.packets.insert(at, Packet { seq, time, data });
        }
        if self.packets.len() > PACKETS {
            self.packets.pop_front();
        }
    }

    /// The delay from recording to mixing it aims for, when frames are decoded `lead` microseconds before they are mixed.
    pub fn target(&self, lead: i64) -> i64 {
        let mut sorted = [0i64; NEEDS];
        let n = self.needs.len();
        for (s, &need) in sorted.iter_mut().zip(&self.needs) {
            *s = need;
        }
        sorted[..n].sort_unstable();
        let need = sorted[(n.saturating_sub(1) as f64 * QUANTILE).ceil() as usize];
        (need + lead + MARGIN).clamp(0, MAX_DELAY)
    }

    /// What to queue next, if its first sample will be mixed at `at`.
    pub fn next(&mut self, at: i64, lead: i64) -> Step {
        if let (true, Some((seq, time))) = (self.talking, self.last) {
            let Some(front) = self.packets.front() else {
                // Lost, late or a pause: only the next packet tells.
                return self.conceal(CONCEALED);
            };
            // In a pause time passes without packets; lost ones are counted.
            let passed = (front.time - time + FRAME_US / 2) / FRAME_US;
            if passed == i64::from(front.seq.wrapping_sub(seq)) && passed <= CONCEALED + 1 {
                return match self.conceal(passed - 1) {
                    Step::Wait => self.play(at, lead, 0),
                    conceal => conceal,
                };
            }
            self.talking = false;
        }
        let Some(front) = self.packets.front() else {
            return Step::Wait;
        };
        let early = front.time + self.target(lead) - at;
        if early > lead {
            return Step::Wait;
        }
        self.late = 0.0;
        self.play(at, lead, early.max(0))
    }

    /// Conceals a frame unless `most` were since the last packet; then the voice paused, or the next packet's turn has
    /// come.
    fn conceal(&mut self, most: i64) -> Step {
        self.talking = self.concealed < most;
        if !self.talking {
            return Step::Wait;
        }
        self.concealed += 1;
        Step::Conceal
    }

    /// Plays the first packet held at `at + after`.
    fn play(&mut self, at: i64, lead: i64, after: i64) -> Step {
        let (at, target) = (at + after, self.target(lead));
        // Held up on the way, then all at once: only the end is worth hearing.
        if at - self.packets[0].time - target > EXCESS {
            while self.packets.len() > 1 && at - self.packets[1].time >= target {
                self.packets.pop_front();
            }
            self.late = 0.0;
        }
        let Some(packet) = self.packets.pop_front() else {
            return Step::Wait;
        };
        let late = (at - packet.time - target) as f64;
        self.late += (late - self.late) * 0.1;
        self.last = Some((packet.seq, packet.time));
        (self.talking, self.concealed) = (true, 0);
        let speed = if self.late.abs() < SLACK {
            1.0
        } else {
            1.0 + (self.late / 1e6).clamp(-BEND, BEND)
        };
        Step::Play {
            data: packet.data,
            after,
            speed,
        }
    }

    /// The time of the packet played last.
    pub fn playing(&self) -> Option<i64> {
        self.last.map(|(_, time)| time)
    }
}
