//! A generated voice for tests of what the microphone goes through (ADR 0187): syllables of vowels that glide into each other,
//! hisses, and pauses. RNNoise, which was trained on people, takes it for speech.

use std::f32::consts::TAU;

use civbb_audio::RATE;

/// Numbers from 0 to 1, the same for the same `seed`.
pub fn random(mut seed: u32) -> impl FnMut() -> f32 {
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    }
}

pub fn rms(sound: &[f32]) -> f32 {
    (sound.iter().map(|s| s * s).sum::<f32>() / sound.len().max(1) as f32).sqrt()
}

/// `sound` with an RMS of `db` below full scale.
pub fn level(mut sound: Vec<f32>, db: f32) -> Vec<f32> {
    let gain = 10f32.powf(db / 20.0) / rms(&sound);
    sound.iter_mut().for_each(|s| *s *= gain);
    sound
}

/// Resonances a sound goes through one after the other.
#[derive(Default)]
struct Mouth([[f32; 2]; 5]);

impl Mouth {
    /// The next sample through resonances at `(Hz, Hz wide)`.
    fn step(&mut self, mut s: f32, at: [(f32, f32); 5]) -> f32 {
        for (last, (hz, wide)) in self.0.iter_mut().zip(at) {
            let r = (-TAU / 2.0 * wide / RATE as f32).exp();
            let (a, b) = (2.0 * r * (TAU * hz / RATE as f32).cos(), -r * r);
            s = (1.0 - a - b) * s + a * last[0] + b * last[1];
            *last = [s, last[0]];
        }
        s
    }
}

/// `seconds` of a voice of about `pitch` Hz with an RMS of -22 dBFS, pauses of 0.3 to 0.6 s after every seventh syllable.
pub fn voice(seconds: usize, pitch: f32, seed: u32) -> Vec<f32> {
    // Resonances of a, e, i, o and u, a man's; a woman's lie higher.
    let vowels = [
        [768.0, 1333.0, 2522.0],
        [580.0, 1799.0, 2605.0],
        [342.0, 2322.0, 3000.0],
        [497.0, 910.0, 2459.0],
        [378.0, 997.0, 2343.0],
    ];
    let higher = if pitch > 160.0 { 1.17 } else { 1.0 };
    let mut random = random(seed);
    let samples = seconds * RATE as usize;
    let mut out: Vec<f32> = Vec::with_capacity(samples + RATE as usize);
    let (mut from, mut phase, mut mouth) = (vowels[0], 0.0f32, Mouth::default());
    for syllable in 1.. {
        if out.len() >= samples {
            break;
        }
        let long = (RATE as f32 * (0.12 + 0.13 * random())) as usize;
        let to = vowels[(random() * 4.99) as usize];
        let [first, last] = [0; 2].map(|_| pitch * (0.85 + 0.4 * random()));
        let loud = 10.0 * (1.0 + random());
        for i in 0..long {
            let t = i as f32 / long as f32;
            phase = (phase + (first + (last - first) * t) / RATE as f32).fract();
            // Air let through and shut off suddenly; the lips let out changes only.
            let open = |p: f32| {
                if (0.0..0.6).contains(&p) {
                    p * p * (0.6 - p)
                } else {
                    0.0
                }
            };
            let air = open(phase) - open(phase - pitch / RATE as f32) + 0.0004 * (random() - 0.5);
            let at = |k: usize| (from[k] + (to[k] - from[k]) * (t * 2.5).min(1.0)) * higher;
            let resonances = [
                (at(0), 80.0),
                (at(1), 100.0),
                (at(2), 140.0),
                (3500.0 * higher, 200.0),
                (4500.0 * higher, 250.0),
            ];
            let fade = (t / 0.15).min(1.0) * ((1.0 - t) / 0.25).min(1.0);
            out.push(mouth.step(air, resonances) * fade * loud);
        }
        from = to;
        if random() < 0.4 {
            let long = (RATE as f32 * (0.06 + 0.06 * random())) as usize;
            let (hz, mut teeth, mut before) = (3500.0 + 3500.0 * random(), Mouth::default(), 0.0);
            let hiss = (0..long).map(|_| {
                let s = teeth.step(
                    random() - 0.5,
                    [(hz, 1500.0), (hz, 1500.0), (0.0, 1e5), (0.0, 1e5), (0.0, 1e5)],
                );
                s - std::mem::replace(&mut before, s)
            });
            let hiss = level(hiss.collect(), -38.0);
            let fade = |i: usize| (i.min(long - 1 - i) as f32 / 480.0).min(1.0);
            out.extend(hiss.iter().enumerate().map(|(i, s)| s * fade(i)));
        }
        let pause = match syllable {
            s if s % 7 == 0 => 0.3 + 0.3 * random(),
            s if s % 3 == 0 => 0.04,
            _ => 0.0,
        };
        out.resize(out.len() + (RATE as f32 * pause) as usize, 0.0);
    }
    out.truncate(samples);
    level(out, -22.0)
}
