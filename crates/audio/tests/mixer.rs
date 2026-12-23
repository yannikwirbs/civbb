//! The mixer stepped by hand, without a device (ADR 0158): sums and gains, what a source does at its end, the
//! normaliser's loudness, and that nothing passes the limiter.

use std::f32::consts::TAU;

use civbb_audio::level::{BOOST, CEILING, Limiter, TARGET};
use civbb_audio::mixer::{Control, MAX_GAIN, Mixer, SOURCES, Source, Spec, mixer as pair};
use civbb_audio::{CHANNELS, RATE};

const MONO: Spec = Spec {
    stereo: false,
    normalise: false,
    spatial: 0.0,
    capacity: RATE as usize * 8,
};
const STEREO: Spec = Spec { stereo: true, ..MONO };
const VOICE: Spec = Spec {
    normalise: true,
    ..MONO
};

fn source(control: &mut Control, spec: Spec, gain: f32, samples: &[f32]) -> Source {
    let mut s = control.add(spec, gain).expect("room for a source");
    assert_eq!(s.push(samples), samples.len() / if spec.stereo { CHANNELS } else { 1 });
    s
}

/// `frames` frames, rendered in steps that match no block size.
fn render(mixer: &mut Mixer, frames: usize) -> Vec<[f32; CHANNELS]> {
    let mut out = vec![0.0; frames * CHANNELS];
    for part in out.chunks_mut(441 * CHANNELS) {
        mixer.render(part);
    }
    out.as_chunks().0.to_vec()
}

fn sine(hz: f32, amplitude: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| amplitude * (TAU * hz * i as f32 / RATE as f32).sin())
        .collect()
}

fn rms(frames: &[[f32; CHANNELS]]) -> f32 {
    (frames.iter().map(|f| f[0] * f[0]).sum::<f32>() / frames.len() as f32).sqrt()
}

#[test]
fn sources_are_summed_with_their_gains() {
    let (mut control, mut mixer) = pair();
    let mono: Vec<f32> = (0..1000).map(|i| i as f32 / 4000.0).collect();
    let stereo: Vec<f32> = (0..1000).flat_map(|i| [0.1, i as f32 / -5000.0]).collect();
    let _a = source(&mut control, MONO, 0.5, &mono);
    let _b = source(&mut control, STEREO, 2.0, &stereo);
    let out = render(&mut mixer, 1000 + Limiter::DELAY);
    assert_eq!(mixer.sources(), 2);
    assert!(
        out[..Limiter::DELAY].iter().all(|f| *f == [0.0; 2]),
        "the limiter's delay"
    );
    for (i, f) in out[Limiter::DELAY..].iter().enumerate() {
        let want = [mono[i] * 0.5 + 0.2, mono[i] * 0.5 + stereo[i * 2 + 1] * 2.0];
        assert!(
            (0..2).all(|c| (f[c] - want[c]).abs() < 1e-6),
            "frame {i}: {f:?}, not {want:?}"
        );
    }
}

#[test]
fn a_gain_change_is_a_ramp_and_bad_gains_are_cut() {
    let (mut control, mut mixer) = pair();
    let s = source(&mut control, MONO, 1.0, &[0.2; 9600]);
    render(&mut mixer, 960);
    s.set_gain(0.0);
    let out = render(&mut mixer, 1440);
    let steepest = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
    assert!(steepest < 0.2 / 400.0, "a step of {steepest}");
    assert_eq!(out.last(), Some(&[0.0; 2]));
    for (gain, heard) in [(100.0, 0.1 * MAX_GAIN), (-1.0, 0.0), (f32::NAN, 0.0)] {
        let (mut control, mut mixer) = pair();
        let _s = source(&mut control, MONO, gain, &[0.1; 960]);
        let last = render(&mut mixer, 960)[959][0];
        assert!((last - heard).abs() < 1e-6, "gain {gain}: {last}");
    }
}

#[test]
fn a_dropped_source_plays_out_and_makes_room() {
    let (mut control, mut mixer) = pair();
    let mut held: Vec<Source> = (0..SOURCES)
        .map(|_| source(&mut control, MONO, 1.0, &[0.001; 100]))
        .collect();
    assert!(control.add(MONO, 1.0).is_none(), "the mixer took none yet");
    render(&mut mixer, 50);
    assert_eq!(held[0].queued(), 50);
    let late = source(&mut control, MONO, 1.0, &[0.5; 100]);
    held.clear();
    render(&mut mixer, 40);
    assert_eq!(mixer.sources(), SOURCES, "still playing out");
    render(&mut mixer, 10);
    assert_eq!(mixer.sources(), 0);
    let out = render(&mut mixer, 100 + Limiter::DELAY);
    assert_eq!(
        (mixer.sources(), late.queued()),
        (1, 0),
        "the waiting one got its place"
    );
    assert!(out.iter().any(|f| (f[0] - 0.5).abs() < 1e-6));
}

/// The user's volume (ADR 0172) is a ramp too, comes before the limiter and cannot raise anything.
#[test]
fn the_volume_turns_everything_down() {
    let (mut control, mut mixer) = pair();
    let _loud = source(&mut control, MONO, MAX_GAIN, &[0.1; RATE as usize]);
    let _quiet = source(&mut control, STEREO, 1.0, &[0.1; RATE as usize]);
    render(&mut mixer, RATE as usize / 100 + Limiter::DELAY);
    let mut at = |volume: f32| {
        control.set_volume(volume);
        let out = render(&mut mixer, RATE as usize / 10);
        let step = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        assert!(step < 0.01, "a jump by {step}");
        out[out.len() - 1][0]
    };
    let heard = [1.0, 0.5, 0.0, 7.0, f32::NAN].map(&mut at);
    for (heard, want) in heard.into_iter().zip([0.5, 0.25, 0.0, 0.5, 0.0]) {
        assert!((heard - want).abs() < 1e-3, "{heard}, not {want}");
    }
}

#[test]
fn nothing_passes_the_limiter() {
    let noise = |seed: u32, scale: f32| -> Vec<f32> {
        let mut x = seed;
        (0..RATE)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x as i32 as f32 / i32::MAX as f32) * scale
            })
            .collect()
    };
    let mut clicks = vec![0.0; RATE as usize];
    clicks.iter_mut().step_by(777).for_each(|s| *s = f32::MAX);
    let mut broken = noise(3, 0.5);
    for (i, bad) in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY].iter().enumerate() {
        broken[1000 + i] = *bad;
    }
    let inputs = [
        ("full scale", vec![noise(1, 1.0)]),
        ("many", (0..40).map(|i| noise(i + 7, 1.0)).collect()),
        ("huge", vec![noise(2, 1e30)]),
        ("clicks", vec![clicks]),
        ("not finite", vec![broken]),
        ("a step", vec![[vec![0.0; 5000], vec![1e6; 5000]].concat()]),
    ];
    for (name, sources) in inputs {
        for spec in [MONO, VOICE] {
            let (mut control, mut mixer) = pair();
            let _held: Vec<_> = sources
                .iter()
                .map(|s| source(&mut control, spec, MAX_GAIN, s))
                .collect();
            let out = render(&mut mixer, RATE as usize + 1000);
            let peak = out.iter().flatten().fold(0.0f32, |p, s| p.max(s.abs()));
            assert!(out.iter().flatten().all(|s| s.is_finite()), "{name}");
            assert!(peak <= CEILING, "{name}: {peak}");
            assert!(peak > 0.05, "{name}: silenced ({peak})");
        }
    }
}

#[test]
fn the_limiter_ramps_instead_of_clipping() {
    // Twice the ceiling: a clipper would leave flat tops, the limiter a smaller sine.
    let (mut control, mut mixer) = pair();
    let _s = source(&mut control, MONO, 2.0, &sine(440.0, CEILING, RATE as usize));
    let out = render(&mut mixer, RATE as usize);
    let settled = &out[RATE as usize / 2..];
    // Peaks may touch the ceiling; two frames there in a row are a cut-off top.
    let flat = settled
        .windows(2)
        .filter(|w| w.iter().all(|f| f[0].abs() >= CEILING))
        .count();
    assert_eq!(flat, 0, "clipped");
    assert!((rms(settled) - CEILING / 2f32.sqrt()).abs() < 0.03, "{}", rms(settled));
}

#[test]
fn voices_come_out_equally_loud() {
    let seconds = |n: f32| (RATE as f32 * n) as usize;
    // A shouting, a normal and a quiet voice end at one loudness; one too quiet for the boost stays below.
    for (amplitude, want) in [
        (1.0, TARGET),
        (0.2, TARGET),
        (0.05, TARGET),
        (0.02, 0.02 / 2f32.sqrt() * BOOST),
    ] {
        let (mut control, mut mixer) = pair();
        let _s = source(&mut control, VOICE, 1.0, &sine(300.0, amplitude, seconds(8.0)));
        let out = render(&mut mixer, seconds(8.0));
        let heard = rms(&out[seconds(7.0)..]);
        assert!(
            (heard / want - 1.0).abs() < 0.15,
            "amplitude {amplitude}: {heard}, not {want}"
        );
    }
    // A shout after a quiet passage is down to the target in 100 ms.
    let (mut control, mut mixer) = pair();
    let shout = [sine(300.0, 0.05, seconds(2.0)), sine(300.0, 1.0, seconds(1.0))].concat();
    let _s = source(&mut control, VOICE, 1.0, &shout);
    let out = render(&mut mixer, seconds(3.0));
    let after = rms(&out[seconds(2.1)..seconds(2.2)]);
    assert!(after < TARGET * 1.2, "{after}");
    // A pause's noise is not pulled up.
    let (mut control, mut mixer) = pair();
    let pause = [sine(300.0, 0.2, seconds(1.0)), sine(300.0, 0.001, seconds(3.0))].concat();
    let _s = source(&mut control, VOICE, 1.0, &pause);
    let out = render(&mut mixer, seconds(4.0));
    let noise = rms(&out[seconds(3.0)..]);
    assert!(noise < 0.001, "{noise}");
}
