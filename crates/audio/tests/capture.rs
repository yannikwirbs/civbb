//! What a device records becomes 20 ms frames of one channel at 48 kHz with the right times (ADR 0161), whatever its format.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use civbb_audio::RATE;
use civbb_audio::capture::frames;
use civbb_audio::opus::FRAME;

#[test]
fn any_format_becomes_frames_with_their_times() {
    for (channels, rate) in [(1u16, 48_000u32), (2, 48_000), (2, 44_100), (1, 16_000), (2, 96_000)] {
        let (mut framer, mut frames) = frames();
        framer.set_format(channels, rate);
        let start = Instant::now();
        // 440 Hz, and what 48 kHz cannot hold.
        let sound = |i: u32| {
            let t = i as f32 / rate as f32;
            let high = if rate > 60_000 {
                0.3 * (TAU * 40_000.0 * t).sin()
            } else {
                0.0
            };
            0.5 * (TAU * 440.0 * t).sin() + high
        };
        let block = rate / 100;
        let mut got = Vec::new();
        for b in 0..50 {
            let samples: Vec<f32> = (b * block..(b + 1) * block)
                // The same from every channel.
                .flat_map(|i| std::iter::repeat_n(sound(i), channels.into()))
                .collect();
            framer.push(&samples, start + Duration::from_millis(10) * b);
            while let Some(frame) = frames.pop() {
                got.push(frame);
            }
        }
        assert!((24..=25).contains(&got.len()), "{} frames at {rate} Hz", got.len());
        let (mut error, mut late) = (0.0f32, 0.0f64);
        for (k, frame) in got.iter().enumerate() {
            let at = frame.at.duration_since(start).as_secs_f64();
            late = late.max((at - k as f64 * 0.02).abs());
            // The converter's 32 samples have to fill first.
            for (i, s) in frame.samples.iter().enumerate().skip(if k == 0 { 200 } else { 0 }) {
                // It is behind by up to 16 of the device's samples.
                let behind = if rate == RATE { 0.0 } else { 16.0 / rate as f32 };
                let t = (k * FRAME + i) as f32 / RATE as f32 - behind;
                error = error.max((s - 0.5 * (TAU * 440.0 * t).sin()).abs());
            }
        }
        eprintln!("{channels} x {rate} Hz: off by {error}, times by {:.3} ms", late * 1e3);
        assert!(error < 0.01, "{channels} x {rate} Hz: off by {error}");
        assert!(late < 1e-4, "{channels} x {rate} Hz: {late} s");
    }
}

#[test]
fn frames_nobody_takes_are_lost_and_a_new_device_starts_a_new_frame() {
    let (mut framer, mut frames) = frames();
    let start = Instant::now();
    for i in 0..100u32 {
        framer.push(&[0.1; FRAME], start + Duration::from_millis(20) * i);
    }
    let waiting = std::iter::from_fn(|| frames.pop()).count();
    assert!((1..20).contains(&waiting), "{waiting} frames");
    framer.push(&[0.1; FRAME / 2], start);
    framer.set_format(1, RATE);
    framer.push(&[0.2; FRAME], start);
    let frame = frames.pop().expect("a frame");
    assert!(frame.samples.iter().all(|&s| s == 0.2));
}
