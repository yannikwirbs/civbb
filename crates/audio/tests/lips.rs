//! Lip sync (ADR 0172) on a generated voice: a buzz through the resonances of a mouth, and hissing. Each sound gets its
//! viseme, also after Opus, the mouth shuts in pauses and does not flutter, and a room's noise does not move it.

use std::f32::consts::TAU;

use civbb_audio::RATE;
use civbb_audio::lips::{Lips, Mouth};
use civbb_audio::opus::{Decoder, Encoder, FRAME};
use civbb_format::face::Viseme;

/// White noise, the same every time.
fn noise(samples: usize) -> impl Iterator<Item = f32> {
    let mut seed = 0x2545_f491u32;
    (0..samples).map(move |_| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    })
}

/// `sound` through a resonance at `hz`, `wide` Hz wide.
fn resonance(sound: &mut [f32], hz: f32, wide: f32) {
    let r = (-TAU / 2.0 * wide / RATE as f32).exp();
    let (a, b) = (2.0 * r * (TAU * hz / RATE as f32).cos(), -r * r);
    let (mut last, mut before) = (0.0, 0.0);
    for s in sound {
        *s = (1.0 - a - b) * *s + a * last + b * before;
        (before, last) = (last, *s);
    }
}

/// `sound` at `rms`, faded in and out over 10 ms.
fn level(mut sound: Vec<f32>, rms: f32) -> Vec<f32> {
    let was = (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt();
    let (n, fade) = (sound.len(), RATE as usize / 100);
    for (i, s) in sound.iter_mut().enumerate() {
        *s *= rms / was * (i.min(n - 1 - i) as f32 / fade as f32).min(1.0);
    }
    sound
}

/// 0.3 s of a vowel with the resonances `at`: air let through `pitch` times a second, each time shut off suddenly.
fn vowel(at: [f32; 3], pitch: f32) -> Vec<f32> {
    let mut phase = 0.0f32;
    let mut sound: Vec<f32> = (0..RATE * 3 / 10)
        .map(|i| {
            // The pitch falls a little, as at the end of a sentence.
            phase = (phase + pitch * (1.1 - 0.7 * i as f32 / RATE as f32) / RATE as f32).fract();
            if phase < 0.6 {
                phase * phase * (0.6 - phase)
            } else {
                0.0
            }
        })
        .collect();
    // The lips let out changes only.
    for i in (1..sound.len()).rev() {
        sound[i] -= sound[i - 1];
    }
    for (hz, wide) in at
        .into_iter()
        .zip([80.0, 100.0, 140.0])
        .chain([(3500.0, 200.0), (4500.0, 250.0)])
    {
        resonance(&mut sound, hz, wide);
    }
    level(sound, 0.15)
}

/// 0.2 s of hissing around `hz`.
fn hiss(hz: f32, wide: f32, rms: f32) -> Vec<f32> {
    let mut sound: Vec<f32> = noise(RATE as usize / 5).collect();
    // Two in a row, and nothing of the lowest frequencies.
    resonance(&mut sound, hz, wide);
    resonance(&mut sound, hz, wide);
    for i in (1..sound.len()).rev() {
        sound[i] -= sound[i - 1];
    }
    level(sound, rms)
}

/// Other vowels than those `lips.rs` compares with: Hillenbrand et al. (1995), men, then women.
const SPOKEN: [(Viseme, [f32; 3], f32); 10] = [
    (Viseme::Aa, [768.0, 1333.0, 2522.0], 123.0),
    (Viseme::E, [580.0, 1799.0, 2605.0], 127.0),
    (Viseme::I, [342.0, 2322.0, 3000.0], 138.0),
    (Viseme::O, [497.0, 910.0, 2459.0], 129.0),
    (Viseme::U, [378.0, 997.0, 2343.0], 143.0),
    (Viseme::Aa, [936.0, 1551.0, 2815.0], 215.0),
    (Viseme::E, [731.0, 2058.0, 2979.0], 214.0),
    (Viseme::I, [437.0, 2761.0, 3372.0], 227.0),
    (Viseme::O, [555.0, 1035.0, 2828.0], 217.0),
    (Viseme::U, [459.0, 1105.0, 2735.0], 235.0),
];

/// Each sound with the viseme it should give, 0.2 s of silence after each.
fn speech() -> Vec<(Viseme, Vec<f32>)> {
    let vowels = SPOKEN.map(|(viseme, at, pitch)| (viseme, vowel(at, pitch)));
    let hisses = [
        (Viseme::Ss, hiss(6500.0, 1500.0, 0.05)),
        (Viseme::Ch, hiss(3500.0, 1200.0, 0.05)),
    ];
    (vowels.into_iter().chain(hisses))
        .flat_map(|sound| [sound, (Viseme::Sil, vec![0.0; RATE as usize / 5])])
        .collect()
}

fn read(sound: &[f32]) -> Vec<Mouth> {
    let mut lips = Lips::default();
    sound.as_chunks::<FRAME>().0.iter().map(|f| lips.read(f)).collect()
}

/// What Opus makes of it.
fn coded(sound: &[f32]) -> Vec<f32> {
    let (mut encoder, mut decoder) = (Encoder::default(), Decoder::default());
    let frames = sound.as_chunks::<FRAME>().0.iter();
    frames
        .flat_map(|f| {
            let mut out = [0.0; FRAME];
            if let Some(packet) = encoder.encode(f) {
                decoder.decode(Some(packet), &mut out);
            }
            out
        })
        .collect()
}

#[test]
fn a_mouth_shows_what_is_said() {
    let speech = speech();
    let sound: Vec<f32> = speech.iter().flat_map(|(_, s)| s.iter().copied()).collect();
    for (name, sound) in [("spoken", sound.clone()), ("through Opus", coded(&sound))] {
        let mouths = read(&sound);
        let (mut at, mut wrong) = (0, 0);
        for (want, part) in &speech {
            let n = part.len() / FRAME;
            // Two frames until a shape is taken on, one of Opus' delay.
            let shown = &mouths[at + 3..at + n];
            let right = shown.iter().filter(|m| m.viseme == *want).count();
            if *want != Viseme::Sil {
                eprintln!("{name}: {want:?} in {right} of {} frames: {:?}", n - 3, shown[4].viseme);
                wrong += usize::from(right * 2 < n - 3);
                assert!(shown[..n - 5].iter().all(|m| m.viseme != Viseme::Sil && m.level > 0.05));
            } else {
                assert!(right >= n - 4, "{name}: {right} of {n} shut");
            }
            at += n;
        }
        // Vowels lie close to each other: one voice's U is another's O.
        assert!(wrong <= 2, "{wrong} of 12 sounds");
        let changes = mouths.windows(2).filter(|m| m[0].viseme != m[1].viseme).count();
        assert!(changes <= 40, "{changes} changes in 12 sounds");
    }
}

#[test]
fn a_room_does_not_move_the_mouth() {
    let quiet: Vec<f32> = noise(RATE as usize * 60).map(|s| s * 0.003).collect();
    assert!(read(&quiet).iter().all(|m| m.viseme == Viseme::Sil));
    // Nor after someone talked.
    let mut sound = vowel(SPOKEN[0].1, 120.0);
    sound.extend(&quiet);
    assert!(read(&sound)[20..].iter().all(|m| m.viseme == Viseme::Sil));
}

#[test]
fn whatever_comes_is_a_mouth() {
    let mut lips = Lips::default();
    for value in [f32::NAN, f32::INFINITY, 1e30, -1.0, 1e-30, 0.0] {
        for _ in 0..5 {
            assert!((0.0..=1.0).contains(&lips.read(&[value; FRAME]).level));
        }
    }
    // The full level counts for a second or two.
    for _ in 0..100 {
        lips.read(&[0.0; FRAME]);
    }
    let after: Vec<Mouth> = (vowel(SPOKEN[0].1, 120.0).as_chunks::<FRAME>().0.iter())
        .map(|f| lips.read(f))
        .collect();
    assert_eq!(after[8].viseme, Viseme::Aa);
}
