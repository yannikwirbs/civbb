//! Audio (design doc §13, ADR 0158): sources mixed to stereo by the audio callback, a normaliser per voice, a hard
//! limiter on the sum, and the output device.
//!
//! Everything runs at [`RATE`]; devices with other rates are converted by the platform.

pub mod device;
pub mod level;
pub mod mixer;
pub mod opus;

/// Frames per second of every source and of the output.
pub const RATE: u32 = 48_000;
/// Output channels: left, right, interleaved.
pub const CHANNELS: usize = 2;
