//! The output thread (ADR 0158), with a device or without: sources drain in real time and dropping it ends it. The
//! ignored test plays a quiet tone and records what the device was given.

use std::time::{Duration, Instant};

use civbb_audio::RATE;
use civbb_audio::device::{Device, Microphone, Output, inputs, outputs};
use civbb_audio::mixer::{Spec, mixer};

const MONO: Spec = Spec {
    stereo: false,
    normalise: false,
    spatial: 0.0,
    capacity: RATE as usize * 2,
};

#[test]
fn sources_drain_with_or_without_a_device() {
    let (mut control, mixer) = mixer();
    let mut source = control.add(MONO, 1.0).expect("room for a source");
    source.push(&[0.0; RATE as usize / 5]);
    let output = Output::start(mixer, |line| eprintln!("{line}")).expect("a thread");
    let start = Instant::now();
    while source.queued() > 0 {
        assert!(start.elapsed() < Duration::from_secs(20), "{} left", source.queued());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(start.elapsed() > Duration::from_millis(100), "faster than real time");
    eprintln!("latency: {:?}", output.latency());
}

/// A chosen device that is not there is as good as none chosen, and choosing never stops the sound for long.
#[test]
fn a_chosen_device_plays_while_it_is_there() {
    let (mut control, mixer) = mixer();
    let mut source = control.add(MONO, 1.0).expect("room for a source");
    let output = Output::start(mixer, |line| eprintln!("{line}")).expect("a thread");
    let start = Instant::now();
    let there = outputs();
    eprintln!(
        "{} outputs, {} inputs in {:?}",
        there.len(),
        inputs().len(),
        start.elapsed()
    );
    let gone: cpal::DeviceId = match there.first() {
        Some(Device { id, .. }) => cpal::DeviceId::new(id.host(), "no such device"),
        None => return eprintln!("skipped: no devices"),
    };
    for choice in [Some(there[0].id.clone()), Some(gone), None] {
        output.choose(choice);
        source.push(&[0.0; RATE as usize / 5]);
        let start = Instant::now();
        while source.queued() > 0 {
            assert!(start.elapsed() < Duration::from_secs(20), "{} left", source.queued());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// `cargo test -p civbb-audio --test all device:: -- --ignored --nocapture`, on Windows with nothing else playing.
#[test]
#[ignore = "plays an audible tone"]
fn the_device_gets_the_tone() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let (hz, amplitude) = (440.0, 0.05);
    let (mut control, mixer) = mixer();
    let output = Output::start(mixer, |line| eprintln!("{line}")).expect("a thread");
    // An input stream on an output device records what it plays (WASAPI loopback).
    let device = cpal::default_host().default_output_device().expect("an output device");
    let config = device.default_output_config().expect("its format").config();
    let (channels, rate) = (config.channels as usize, config.sample_rate as f32);
    let (sender, recorded) = std::sync::mpsc::channel();
    let recording = device
        .build_input_stream(
            config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| _ = sender.send(data.to_vec()),
            |e| eprintln!("recording: {e}"),
            None,
        )
        .expect("a loopback stream");
    recording.play().expect("recording");
    let mut source = control.add(MONO, 1.0).expect("room for a source");
    let tone = (0..RATE).map(|i| amplitude * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin());
    source.push(&tone.collect::<Vec<_>>());
    drop(source);
    std::thread::sleep(Duration::from_millis(1300));
    eprintln!("latency: {:?}", output.latency());
    drop(recording);
    let left: Vec<f32> = recorded.try_iter().flatten().step_by(channels).collect();
    let loud: Vec<f32> = left
        .iter()
        .copied()
        .skip_while(|s| s.abs() < amplitude / 10.0)
        .collect();
    let middle = &loud[rate as usize / 10..rate as usize * 9 / 10];
    let crossings = middle.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let heard = crossings as f32 / (middle.len() as f32 / rate);
    let peak = middle.iter().fold(0.0f32, |p, s| p.max(s.abs()));
    eprintln!("{heard} Hz, peak {peak} at {rate} Hz");
    assert!((heard - hz).abs() < 5.0, "{heard} Hz");
}

/// `cargo test -p civbb-audio --test all the_microphone -- --ignored --nocapture`: opens the default microphone for a
/// second and prints how loud it was; nothing is kept.
#[test]
#[ignore = "opens the microphone"]
fn the_microphone_gives_frames() {
    let (framer, mut frames) = civbb_audio::capture::frames();
    let microphone = Microphone::start(framer, None, |line| eprintln!("{line}")).expect("a thread");
    let (start, mut got, mut power, mut age) = (Instant::now(), 0, 0.0f32, Duration::ZERO);
    while start.elapsed() < Duration::from_millis(1500) {
        while let Some(frame) = frames.pop() {
            got += 1;
            power = power.max(civbb_audio::opus::power(&frame.samples));
            age = age.max(frame.at.elapsed());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let db = 10.0 * power.max(1e-12).log10();
    eprintln!(
        "{got} frames, loudest {db:.0} dBFS, latency {:?}, oldest {age:?}",
        microphone.latency()
    );
    assert!((30..=76).contains(&got), "{got} frames in 1.5 s");
}
