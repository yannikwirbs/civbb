//! When the frames of a run are: evenly spaced, or as a recorded desk session had them (ADR 0322).

use std::sync::Arc;

/// Which second a frame is at.
#[derive(Clone, Debug, PartialEq)]
pub enum Clock {
    /// So many frames a second.
    Rate(u32),
    /// Frame n is at the n-th of these times, which grow from 0.
    Times(Arc<[f64]>),
}

impl From<u32> for Clock {
    fn from(rate: u32) -> Self {
        Self::Rate(rate)
    }
}

impl Clock {
    /// The seconds after which `frame` frames are made.
    pub fn time(&self, frame: u32) -> f64 {
        match self {
            Self::Rate(rate) => f64::from(frame) / f64::from((*rate).max(1)),
            Self::Times(times) => (times.get(frame as usize).or(times.last())).copied().unwrap_or(0.0),
        }
    }

    /// Frames a second. A recording's frames each last their own time: there it is their number over their seconds, so
    /// in a video of them frame n is right and its time only about.
    pub fn rate(&self) -> f64 {
        match self {
            Self::Rate(rate) => f64::from((*rate).max(1)),
            Self::Times(times) => match times.last() {
                Some(&end) if end > 0.0 => (times.len() - 1) as f64 / end,
                _ => 1.0,
            },
        }
    }

    /// The first frame at `seconds` or later; one after the last where there is none.
    pub fn frame(&self, seconds: f64) -> u32 {
        match self {
            Self::Rate(rate) => (seconds * f64::from(*rate) - 1e-3).ceil().max(0.0) as u32,
            // The log rounds times to 1e-4.
            Self::Times(times) => times.partition_point(|t| *t < seconds - 1e-4) as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_and_times_belong_together() {
        let uneven = Clock::Times([0.0, 0.01, 0.03, 0.1].into());
        for (clock, frames) in [(Clock::Rate(30), 100), (uneven.clone(), 4)] {
            for frame in 0..frames {
                assert_eq!(clock.frame(clock.time(frame)), frame, "{clock:?}");
            }
        }
        assert_eq!(uneven.frame(0.02), 2);
        assert_eq!(uneven.frame(0.2), 4, "after the last");
        assert_eq!(Clock::Rate(30).rate(), 30.0);
        assert!((uneven.rate() - 30.0).abs() < 1e-9, "3 frames in 0.1 s");
    }
}
