//! Where sources are heard from (#223, ADR 0165), stepped by hand: which ear hears a sound first and louder, how it fades
//! with distance, and that moving it makes no clicks.

use std::f32::consts::TAU;

use civbb_audio::level::Limiter;
use civbb_audio::mixer::{Control, Mixer, Source, Spec, mixer};
use civbb_audio::spatial::{Falloff, Place};
use civbb_audio::{CHANNELS, RATE};

const SPATIAL: Spec = Spec {
    stereo: false,
    normalise: false,
    spatial: 1.0,
    capacity: RATE as usize * 4,
};
const AHEAD: [f32; 3] = [0.0, 0.0, -1.0];
const BEHIND: [f32; 3] = [0.0, 0.0, 1.0];
const LEFT: [f32; 3] = [-1.0, 0.0, 0.0];
const RIGHT: [f32; 3] = [1.0, 0.0, 0.0];
const ABOVE: [f32; 3] = [0.0, 1.0, 0.0];

fn source(control: &mut Control, spec: Spec, samples: &[f32], place: Place) -> Source {
    let mut s = control.add(spec, 1.0).expect("room for a source");
    s.push(samples);
    s.place(place);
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

/// Half a second of a buzz as a voice makes it, 120 Hz and harmonics up to 6 kHz, quiet enough for the limiter.
fn buzz() -> Vec<f32> {
    (0..RATE / 2)
        .map(|i| {
            let phase = 120.0 * i as f32 / RATE as f32;
            (1..=50)
                .map(|k| (TAU * (phase * k as f32 + (k * k) as f32 * 0.1)).sin())
                .sum::<f32>()
                * 0.01
        })
        .collect()
}

/// What each ear hears of the buzz from `place`, once settled.
fn heard(place: Place) -> [Vec<f32>; CHANNELS] {
    let (mut control, mut mixer) = mixer();
    let sound = buzz();
    let _s = source(&mut control, SPATIAL, &sound, place);
    let out = render(&mut mixer, sound.len());
    [0, 1].map(|ear| out[1000..].iter().map(|f| f[ear]).collect())
}

fn db(samples: &[f32]) -> f32 {
    10.0 * (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).log10()
}

/// The level of `samples` above some 3 kHz: of their differences' differences.
fn high_db(samples: &[f32]) -> f32 {
    let edges: Vec<f32> = samples.windows(3).map(|w| w[0] - 2.0 * w[1] + w[2]).collect();
    db(&edges)
}

/// How many samples later the right ear hears the sound than the left, where the two are most alike.
fn later(ears: &[Vec<f32>; CHANNELS]) -> i32 {
    let [left, right] = ears;
    let alike = |lag: i32| -> f32 {
        (100..left.len() - 100)
            .map(|i| left[i] * right[(i as i32 + lag) as usize])
            .sum()
    };
    (-60..=60).max_by(|&a, &b| alike(a).total_cmp(&alike(b))).expect("lags")
}

#[test]
fn the_nearer_ear_hears_a_source_first_and_louder_at_every_distance() {
    let falloff = Falloff::default();
    let mut last = f32::INFINITY;
    for distance in [0.5, 1.0, 2.0, 5.0, 10.0, 20.0] {
        let place = |to: [f32; 3]| Place {
            towards: to.map(|x| x * distance),
            gain: falloff.gain(distance),
        };
        let [ahead, left, right] = [AHEAD, LEFT, RIGHT].map(|to| heard(place(to)));
        for ear in [0, 1] {
            // Mirror images, but for the rounding.
            assert!((db(&left[ear]) - db(&right[1 - ear])).abs() < 0.01);
            assert!((db(&ahead[ear]) - db(&ahead[1 - ear])).abs() < 0.01);
        }
        let (level, time) = (db(&left[0]) - db(&left[1]), later(&left));
        eprintln!(
            "{distance} m: ahead {:.1} dB, left {:.1} dB in the left ear, {level:.1} dB louder and {time} samples earlier",
            db(&ahead[0]),
            db(&left[0])
        );
        assert!((4.0..20.0).contains(&level), "{level} dB louder at {distance} m");
        // 0.6 to 0.85 ms, a head's width.
        assert!((29..=41).contains(&time), "{time} samples earlier at {distance} m");
        assert_eq!((later(&right), later(&ahead)), (-time, 0));
        // The distance takes from each what the falloff says.
        let full = heard(Place {
            towards: LEFT,
            gain: 1.0,
        });
        let lost = db(&full[0]) - db(&left[0]) + 20.0 * falloff.gain(distance).log10();
        assert!(lost.abs() < 0.1, "{lost} dB off at {distance} m");
        let now = db(&ahead[0]);
        assert!(now < last || distance <= falloff.near, "not quieter at {distance} m");
        last = now;
    }
}

#[test]
fn ahead_above_and_behind_sound_different() {
    let [ahead, above, behind] = [AHEAD, ABOVE, BEHIND].map(|towards| heard(Place { towards, gain: 1.0 }));
    // The ear shades what comes from behind.
    let bright = |ears: &[Vec<f32>; CHANNELS]| high_db(&ears[0]) - db(&ears[0]);
    eprintln!(
        "highs: {:.1}, {:.1}, {:.1} dB",
        bright(&ahead),
        bright(&above),
        bright(&behind)
    );
    assert!(bright(&ahead) > bright(&behind) + 1.0);
    let unlike: f32 = (ahead[0].iter().zip(&above[0])).map(|(a, b)| (a - b).powi(2)).sum();
    assert!(unlike > 0.1 * ahead[0].iter().map(|a| a * a).sum::<f32>());
    assert_eq!(later(&above), 0);
}

#[test]
fn sound_fades_to_nothing_without_a_step() {
    let falloff = Falloff::default();
    assert_eq!([0.0, 1.0].map(|d| (falloff.gain(d) * 1000.0).round()), [1000.0; 2]);
    let gains: Vec<f32> = (0..3000).map(|cm| falloff.gain(cm as f32 / 100.0)).collect();
    assert!(gains.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.006));
    assert!(falloff.gain(15.0) > 0.08, "{}", falloff.gain(15.0));
    assert!(falloff.gain(24.0) < 0.003, "{}", falloff.gain(24.0));
    assert!(gains[2500..].iter().all(|g| *g == 0.0));
    for broken in [f32::NAN, f32::INFINITY] {
        assert_eq!(falloff.gain(broken), 0.0);
    }
    assert_eq!(Falloff { near: 0.0, far: 0.0 }.gain(0.0), 0.0);
}

#[test]
fn moving_a_source_makes_no_clicks() {
    // A click is a bend no 200 Hz tone has: the largest second difference tells.
    let tone: Vec<f32> = (0..RATE * 2)
        .map(|i| 0.3 * (TAU * 200.0 * i as f32 / RATE as f32).sin())
        .collect();
    let sharpest = |mut place: Box<dyn FnMut(usize) -> Place>| {
        let (mut control, mut mixer) = mixer();
        let s = source(&mut control, SPATIAL, &tone, place(0));
        let mut all = Vec::new();
        for step in 0..tone.len() / 256 {
            s.place(place(step));
            let mut out = [0.0; 256 * CHANNELS];
            mixer.render(&mut out);
            all.extend_from_slice(out.as_chunks::<CHANNELS>().0);
        }
        // From where the sound has come through.
        (all[1000..].windows(3))
            .flat_map(|w| [0, 1].map(|c| (w[0][c] - 2.0 * w[1][c] + w[2][c]).abs()))
            .fold(0.0, f32::max)
    };
    let circle = |turn: f32| [(TAU * turn).sin(), 0.0, -(TAU * turn).cos()];
    let still = sharpest(Box::new(|_| Place {
        towards: LEFT,
        gain: 1.0,
    }));
    let turning = sharpest(Box::new(move |i| Place {
        towards: circle(i as f32 / 180.0),
        gain: 1.0,
    }));
    let jumping = sharpest(Box::new(move |i| Place {
        towards: if i / 20 % 2 == 0 { LEFT } else { RIGHT },
        gain: if i / 30 % 2 == 0 { 1.0 } else { 0.0 },
    }));
    eprintln!("still {still:.6}, turning {turning:.6}, jumping {jumping:.6}");
    assert!(turning < still * 1.3, "{turning} against {still}");
    assert!(jumping < still * 2.0, "{jumping} against {still}");
}

#[test]
fn a_source_is_silent_until_placed_and_rings_out() {
    let (mut control, mut mixer) = mixer();
    let mut s = control.add(SPATIAL, 1.0).expect("room for a source");
    s.push(&[0.5; 2000]);
    assert!(render(&mut mixer, 1000).iter().all(|f| *f == [0.0; 2]));
    s.place(Place {
        towards: AHEAD,
        gain: 1.0,
    });
    let out = render(&mut mixer, 1000);
    let step = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
    assert!(
        out[999][0].abs() > 0.05 && step < 0.01,
        "{:?}, a step of {step}",
        out[999]
    );
    // One sample just before the source ends is heard whole.
    let ring = |last: bool| {
        let (mut control, mut mixer) = civbb_audio::mixer::mixer();
        let mut sound = vec![0.0; 480];
        sound[if last { 479 } else { 0 }] = 0.5;
        drop(source(
            &mut control,
            SPATIAL,
            &sound,
            Place {
                towards: RIGHT,
                gain: 1.0,
            },
        ));
        let mut out = Vec::new();
        for _ in 0..4 {
            let mut block = [0.0; 480 * CHANNELS];
            mixer.render(&mut block);
            out.extend(block);
        }
        assert_eq!(mixer.sources(), 0);
        let from = if last { 479 } else { 0 } + Limiter::DELAY;
        out[from * CHANNELS..][..200 * CHANNELS].to_vec()
    };
    assert_eq!(ring(true), ring(false));
}

#[test]
fn stereo_sources_are_heard_from_one_place() {
    let stereo = Spec {
        stereo: true,
        ..SPATIAL
    };
    let place = Place {
        towards: LEFT,
        gain: 1.0,
    };
    let sound = buzz();
    let halves: Vec<f32> = sound.iter().flat_map(|s| [s * 2.0, 0.0]).collect();
    let [mono, both] = [(SPATIAL, &sound), (stereo, &halves)].map(|(spec, samples)| {
        let (mut control, mut mixer) = mixer();
        let _s = source(&mut control, spec, samples, place);
        render(&mut mixer, 5000)
    });
    assert_eq!(mono, both);
}

#[test]
fn half_spatial_is_between_the_two() {
    let sound = buzz();
    let heard = |spatial: f32| {
        let (mut control, mut mixer) = mixer();
        let place = Place {
            towards: LEFT,
            gain: 1.0,
        };
        let _s = source(&mut control, Spec { spatial, ..SPATIAL }, &sound, place);
        let out = render(&mut mixer, sound.len());
        [0, 1].map(|ear| out[1000..].iter().map(|f| f[ear]).collect::<Vec<f32>>())
    };
    let differ = |ears: &[Vec<f32>; CHANNELS]| (db(&ears[0]) - db(&ears[1]), later(ears));
    let [(none, _), (half, time), (whole, all)] = [1e-6, 0.5, 1.0].map(|spatial| differ(&heard(spatial)));
    eprintln!("left ear louder by {none:.1}, {half:.1}, {whole:.1} dB, earlier by {time} of {all}");
    assert!(none.abs() < 0.1 && (0.2 * whole..0.8 * whole).contains(&half));
    assert!((all / 2 - time).abs() <= 2);
    // Not at all spatial, it is heard as it is; next to that, as loud.
    let [flat, next] = [0.0, 1e-6].map(|spatial| db(&heard(spatial)[0]));
    assert!((flat - next).abs() < 0.2, "{flat} and {next} dB");
}

#[test]
fn broken_places_do_no_harm() {
    let bad = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN_POSITIVE,
        0.0,
        -1.0,
    ];
    for (i, &a) in bad.iter().enumerate() {
        for &gain in &bad {
            let place = Place {
                towards: [a, bad[(i + 1) % bad.len()], bad[(i + 3) % bad.len()]],
                gain,
            };
            let ears = heard(place);
            assert!(ears.iter().flatten().all(|s| s.is_finite()), "{place:?}");
        }
    }
    let nowhere = heard(Place {
        towards: [0.0; 3],
        gain: 1.0,
    });
    assert_eq!(
        nowhere,
        heard(Place {
            towards: AHEAD,
            gain: 1.0
        })
    );
}
