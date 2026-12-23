//! How sound reaches the left ear of a rigid sphere, for `build.rs` and [`crate::spatial`] alike: the build takes this delay
//! out of the measured responses so that neighbouring ones line up, playing puts it back (ADR 0165).

use std::f32::consts::{FRAC_PI_2, PI};

/// Samples of each response.
pub const TAPS: usize = 96;
/// Directions tabled per turn: every 10 degrees from ahead over the left.
pub const TURN: usize = 36;
/// Heights tabled: every 15 degrees from below to above.
pub const RISE: usize = 13;
/// The head's radius (8.75 cm) in samples of sound at 48 kHz.
const RADIUS: f32 = 0.0875 / 343.0 * 48_000.0;
/// Samples on each side of a fractional shift.
const REACH: usize = 4;

/// Samples later than at the head's centre that sound arrives at the left ear (Woodworth's formula), -12.2 to 19.2, when
/// `left` is how far to the left it comes from: 1 straight from the left, -1 from the right.
pub fn delay(left: f32) -> f32 {
    let angle = left.clamp(-1.0, 1.0).acos();
    if angle < FRAC_PI_2 {
        -RADIUS * left
    } else {
        RADIUS * (angle - FRAC_PI_2)
    }
}

/// The filter that delays by `fraction` (0 to 1) of a sample, 3 samples late.
pub fn between(fraction: f32) -> [f32; 2 * REACH] {
    let mut taps = std::array::from_fn(|k| {
        let x = k as f32 - (REACH - 1) as f32 - fraction;
        let sinc = if x.abs() < 1e-4 { 1.0 } else { (PI * x).sin() / (PI * x) };
        sinc * (0.5 + 0.5 * (PI * x / REACH as f32).clamp(-PI, PI).cos())
    });
    let sum: f32 = taps.iter().sum();
    taps.iter_mut().for_each(|t| *t /= sum);
    taps
}
