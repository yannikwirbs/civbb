//! The server clock as the client estimates it (design doc §12 Timing, ADR 0148): an offset to the local clock from
//! pings on the control stream, taken from the pong with the shortest round trip of the last few.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::time::Instant;

/// Pongs the estimate picks from: the last 16 s at one ping a second.
const WINDOW: usize = 16;
/// The latest server time believed, in microseconds: 285 years. Sums and differences of times up to it cannot overflow.
const LATEST: u64 = 1 << 53;

/// The local clock and its offset to the node's, shared by the network thread (which sets the offset) and the
/// simulation. Times are microseconds.
#[derive(Debug)]
pub struct Clock {
    epoch: Instant,
    offset: AtomicI64,
    /// How often the node began to number its players anew: whatever is kept by [`civbb_protocol::PlayerId`] is about others.
    numbering: AtomicU32,
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            epoch: Instant::now(),
            offset: AtomicI64::new(0),
            numbering: AtomicU32::new(0),
        }
    }
}

impl Clock {
    /// The local clock: microseconds since this clock was made.
    pub fn local(&self) -> i64 {
        self.epoch.elapsed().as_micros() as i64
    }

    /// The server clock now, as estimated.
    pub fn now(&self) -> i64 {
        self.local() + self.offset.load(Ordering::Relaxed)
    }

    /// Sets the estimated server clock minus the local one.
    pub fn set(&self, offset: i64) {
        self.offset.store(offset, Ordering::Relaxed);
    }

    /// Changes when the node's players are numbered anew.
    pub fn numbering(&self) -> u32 {
        self.numbering.load(Ordering::Relaxed)
    }

    /// The node numbers its players anew.
    pub(crate) fn renumber(&self) {
        self.numbering.fetch_add(1, Ordering::Relaxed);
    }
}

/// The server time whose low 32 bits are `time` (a datagram's) nearest to the server time `now`.
pub fn expand(time: u32, now: i64) -> i64 {
    now + i64::from(time.wrapping_sub(now as u32) as i32)
}

/// Offsets measured by pings: each pong gives the server clock at about the middle of its round trip; the pong with
/// the shortest round trip of the last [`WINDOW`] is the one queues delayed least.
#[derive(Debug, Default)]
pub struct Estimator {
    /// Round trip and offset per pong, oldest first.
    pongs: VecDeque<(i64, i64)>,
}

impl Estimator {
    /// Takes a pong to a ping sent at local time `sent`, received at `received`, saying the server clock was `server`;
    /// returns the offset (server minus local) to use now, or `None` if the times, both the node's word, cannot be.
    pub fn pong(&mut self, sent: u64, server: u64, received: i64) -> Option<i64> {
        if server > LATEST || sent > received as u64 {
            return None;
        }
        let (sent, server) = (sent as i64, server as i64);
        if self.pongs.len() == WINDOW {
            self.pongs.pop_front();
        }
        self.pongs.push_back((received - sent, server - (sent + received) / 2));
        Some(self.best().1)
    }

    /// The shortest round trip of the window, if a pong arrived.
    pub fn round_trip(&self) -> Option<i64> {
        (!self.pongs.is_empty()).then(|| self.best().0)
    }

    fn best(&self) -> (i64, i64) {
        // The newest of equal round trips, which drifted least.
        (self.pongs.iter().rev().min_by_key(|(rtt, _)| *rtt).copied()).unwrap_or_default()
    }
}
