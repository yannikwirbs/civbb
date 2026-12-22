//! Interest management (design doc §12, ADR 0156): how often a receiver hears a sender, from the distance between
//! them, and at which ticks.
//!
//! Visibility and friendship (M1.7) become further inputs of [`Rate::at`].

use std::time::Duration;

use civbb_protocol::PlayerId;

/// Time between an instance's ticks: 60 Hz, twice the rate of poses.
pub const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Up to this many metres a sender is heard at the full rate.
pub const NEAR: f32 = 10.0;
/// Up to this many metres it is heard at half the rate, past it at the low one.
pub const FAR: f32 = 25.0;
/// How much further than a band's edge a sender gets before its rate drops, so nobody flickers between two.
pub const HYSTERESIS: f32 = 1.15;

/// How often a receiver hears a sender.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Rate {
    /// Every pose: 30 Hz.
    #[default]
    Full,
    /// 15 Hz.
    Half,
    /// 5 Hz.
    Low,
}

impl Rate {
    /// The rate for a sender `distance` metres away that was heard at `self` so far. One whose voice the receiver hears
    /// moves at the full rate: people look at who talks.
    pub fn at(self, distance: f32, speaking: bool) -> Rate {
        if speaking {
            return Rate::Full;
        }
        let past = |edge: f32, slower: bool| distance > if slower { edge } else { edge * HYSTERESIS };
        if past(FAR, self == Rate::Low) {
            Rate::Low
        } else if past(NEAR, self != Rate::Full) {
            Rate::Half
        } else {
            Rate::Full
        }
    }

    /// Ticks from one update to the next. At the full rate every tick may send, and new poses set the pace.
    fn ticks(self) -> u64 {
        match self {
            Rate::Full => 1,
            Rate::Half => 4,
            Rate::Low => 12,
        }
    }

    /// The first tick from `from` on at which `receiver` may hear `sender`. Each pair has its own slot in the
    /// period: a receiver's slow senders spread over the ticks, and an update sent late does not shift the next.
    pub fn slot(self, from: u64, sender: PlayerId, receiver: PlayerId) -> u64 {
        let phase = u64::from(sender.0) + u64::from(receiver.0);
        from + (phase + self.ticks() - from % self.ticks()) % self.ticks()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_follow_distance_and_drop_only_past_the_hysteresis() {
        for (before, distance, want) in [
            (Rate::Full, 0.0, Rate::Full),
            (Rate::Full, 11.0, Rate::Full),
            (Rate::Full, 12.0, Rate::Half),
            (Rate::Half, 11.0, Rate::Half),
            (Rate::Half, 9.9, Rate::Full),
            (Rate::Half, 28.0, Rate::Half),
            (Rate::Half, 29.0, Rate::Low),
            (Rate::Low, 26.0, Rate::Low),
            (Rate::Low, 24.0, Rate::Half),
            (Rate::Low, 9.0, Rate::Full),
            (Rate::Full, 100.0, Rate::Low),
        ] {
            assert_eq!(before.at(distance, false), want, "{before:?} at {distance} m");
            assert_eq!(before.at(distance, true), Rate::Full);
        }
    }

    #[test]
    fn slots_keep_the_period_and_spread_the_senders() {
        for (rate, period) in [(Rate::Full, 1), (Rate::Half, 4), (Rate::Low, 12)] {
            let mut taken = vec![0; period];
            for sender in 0..24 {
                let slot = |from| rate.slot(from, PlayerId(sender), PlayerId(7));
                let first = slot(100);
                assert!((100..100 + period as u64).contains(&first));
                // Sent on time or late, the next slot is a whole number of periods after the first.
                assert_eq!(slot(first + 1), first + period as u64);
                assert_eq!(slot(first), first);
                taken[first as usize % period] += 1;
            }
            assert!(taken.iter().all(|&n| n == 24 / period), "{rate:?}: {taken:?}");
        }
    }
}
