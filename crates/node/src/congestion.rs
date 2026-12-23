//! How much may be on the way to a client (ADR 0175): Cubic's window, and a trickle beyond it while nothing is acknowledged,
//! so that a line that lost everything is noticed to work again.

use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};

use quinn::congestion::{Controller, ControllerFactory, Cubic, CubicConfig};
use quinn_proto::RttEstimator;

/// Time without an acknowledgement after which the window grows by [`STEP`], and again each time as much passes.
const EVERY: Duration = Duration::from_millis(200);
/// Packets a step lets through.
const STEP: u64 = 2;
/// Steps at most: as long as a client may be silent (`connection::transport`).
const STEPS: u64 = 50;

/// Makes a [`Trickle`] per connection.
pub struct Trickling;

impl ControllerFactory for Trickling {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(Trickle {
            cubic: Cubic::new(Arc::new(CubicConfig::default()), now, mtu),
            mtu: mtu.into(),
            since: now,
            steps: 0,
        })
    }
}

/// Cubic, but not silent once its window is full of packets that were lost. QUIC then sends only probes, at intervals that
/// double, and learns of nothing between them. Packets here are live poses and voice: the first to arrive is acknowledged,
/// which clears the lost ones and ends the trickle.
#[derive(Clone)]
struct Trickle {
    cubic: Cubic,
    mtu: u64,
    /// The last acknowledgement or step.
    since: Instant,
    /// Steps since the newest packet acknowledged was sent.
    steps: u64,
}

impl Trickle {
    /// The steps counted, and the next once it is due. That one is counted when something is sent, so the steps of a time
    /// in which nothing was are not made up for at once.
    fn steps(&self, now: Instant) -> u64 {
        let due = now.saturating_duration_since(self.since) >= EVERY;
        (self.steps + u64::from(due)).min(STEPS)
    }
}

impl Controller for Trickle {
    fn on_sent(&mut self, now: Instant, bytes: u64, last_packet_number: u64) {
        self.cubic.on_sent(now, bytes, last_packet_number);
        let steps = self.steps(now);
        if steps > self.steps {
            (self.steps, self.since) = (steps, now);
        }
    }

    fn on_ack(&mut self, now: Instant, sent: Instant, bytes: u64, app_limited: bool, rtt: &RttEstimator) {
        self.cubic.on_ack(now, sent, bytes, app_limited, rtt);
        // What was sent before this packet is cleared as lost, what was sent after it is still on the way. The first
        // acknowledgement after a stall is often of a packet from before it, which clears nothing.
        let after = now.saturating_duration_since(sent).as_millis() / EVERY.as_millis();
        self.steps = self.steps.min(after as u64);
        if self.steps == 0 {
            self.since = now;
        }
    }

    fn on_congestion_event(&mut self, now: Instant, sent: Instant, persistent: bool, lost: u64) {
        self.cubic.on_congestion_event(now, sent, persistent, lost);
    }

    fn on_mtu_update(&mut self, mtu: u16) {
        self.cubic.on_mtu_update(mtu);
        self.mtu = mtu.into();
    }

    fn window(&self) -> u64 {
        self.cubic.window() + self.steps(Instant::now()) * STEP * self.mtu
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(self.clone())
    }

    fn initial_window(&self) -> u64 {
        self.cubic.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A connection that nothing was acknowledged on since `start`.
    fn trickle(start: Instant) -> Trickle {
        Trickle {
            cubic: Cubic::new(Arc::new(CubicConfig::default()), start, 1200),
            mtu: 1200,
            since: start,
            steps: 0,
        }
    }

    #[test]
    fn a_client_that_acknowledges_nothing_gets_a_trickle_that_ends() {
        let start = Instant::now();
        let mut t = trickle(start);
        let window = t.window();
        for i in 1..=3000 {
            let now = start + Duration::from_millis(10) * i;
            t.on_sent(now, 1200, i.into());
            assert!(t.steps <= u64::from(i) / 20, "{} steps after {i} x 10 ms", t.steps);
        }
        assert_eq!(t.steps, STEPS);
        assert_eq!(t.window(), window + STEPS * STEP * 1200, "however long it goes on");
    }

    #[test]
    fn time_in_which_nothing_was_sent_is_not_made_up_for() {
        let start = Instant::now();
        let mut t = trickle(start);
        let later = start + Duration::from_secs(5);
        assert_eq!(t.steps(later), 1);
        t.on_sent(later, 1200, 1);
        assert_eq!(t.steps(later), 1);
        assert_eq!(t.steps(later + EVERY), 2);
    }
}
