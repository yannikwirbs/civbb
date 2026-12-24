//! Audio (design doc §13, ADR 0158): sources mixed to stereo by the audio callback, a normaliser per voice, a hard
//! limiter on the sum, and the output device.
//!
//! Everything runs at [`RATE`]; devices with other rates are converted by the platform.

pub mod capture;
pub mod clip;
pub mod device;
mod ear;
pub mod level;
pub mod lips;
pub mod mixer;
pub mod opus;
pub mod playout;
pub mod process;
pub mod resample;
pub mod spatial;
pub mod speaker;

/// Frames per second of every source and of the output.
pub const RATE: u32 = 48_000;
/// Output channels: left, right, interleaved.
pub const CHANNELS: usize = 2;
