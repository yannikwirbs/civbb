//! A voice after lost frames (ADR 0176): a gliding tone, which Opus brings back many times too loud, stays about as loud as it
//! was, in what is heard and in what the mouth shows; talking is left as it is, also a word that starts in the gap.

use std::f32::consts::TAU;

use civbb_audio::level::{Guard, Normaliser, TARGET};
use civbb_audio::mixer::mixer;
use civbb_audio::opus::{Decoder, Encoder, FRAME, power};
use civbb_audio::spatial::Place;
use civbb_audio::speaker::Speaker;
use civbb_audio::{CHANNELS, RATE};

/// Seconds of each sound.
const SECONDS: usize = 8;
/// Frames after which a new voice counts as settled: only from then on a loss shows what the guard makes of losses.
const SETTLED: usize = 260;
/// Whistling: from, to (Hz) and glides a second.
const GLIDES: [[f32; 3]; 5] = [
    [300.0, 1500.0, 1.0],
    [800.0, 2500.0, 1.0],
    [800.0, 2500.0, 0.3],
    [1000.0, 1100.0, 5.0],
    [1500.0, 3500.0, 2.0],
];

fn glide([low, high, rate]: [f32; 3], amplitude: f32) -> Vec<f32> {
    let mut phase = 0.0f32;
    (0..RATE as usize * SECONDS)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let hz = (low + high) / 2.0 - (high - low) / 2.0 * (TAU * rate * t).cos();
            phase = (phase + hz / RATE as f32).fract();
            amplitude * (TAU * phase).sin()
        })
        .collect()
}

/// Something like speech: a buzz whose pitch moves around `pitch`, four syllables a second, times `loud` at each moment.
fn speech(pitch: f32, loud: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut phase = 0.0f32;
    (0..RATE as usize * SECONDS)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            phase = (phase + pitch * (1.0 + 0.2 * (TAU * 0.7 * t).sin()) / RATE as f32).fract();
            let buzz: f32 = (1..20).map(|k| (TAU * phase * k as f32).sin() / k as f32).sum();
            buzz * (TAU * 2.0 * t).sin().powi(2) * 0.15 * loud(t)
        })
        .collect()
}

fn db(ratio: f32) -> f32 {
    10.0 * ratio.max(1e-12).log10()
}

/// The packet of each frame, if it has one.
fn encoded(sound: &[f32]) -> Vec<Option<Vec<u8>>> {
    let mut encoder = Encoder::default();
    let frames = sound.as_chunks::<FRAME>().0.iter();
    frames.map(|f| encoder.encode(f).map(<[u8]>::to_vec)).collect()
}

/// Every frame as Opus gives it when those are lost of which `lost` says so, without and with the guard. As in the client, a
/// pause begins with three frames made up.
fn decoded(packets: &[Option<Vec<u8>>], lost: impl Fn(usize) -> bool) -> Vec<([f32; FRAME], [f32; FRAME])> {
    let (mut decoder, mut guard) = (Decoder::default(), Guard::default());
    let mut missing = 0;
    (packets.iter().enumerate())
        .map(|(i, packet)| {
            let packet = packet.as_deref().filter(|_| !lost(i));
            let mut out = [0.0; FRAME];
            missing = if packet.is_some() { 0 } else { missing + 1 };
            if missing > 3 {
                return (out, out);
            }
            if !decoder.decode(packet, &mut out) {
                guard.unsettle();
            }
            let plain = out;
            guard.process(&mut out);
            (plain, out)
        })
        .collect()
}

#[test]
fn a_whistle_comes_back_as_loud_as_it_was() {
    // One frame, and three in a row a second later, at different places of the glide.
    let mut worst = 0.0f32;
    for glide_of in GLIDES {
        let (mut plain, mut held) = (0.0f32, 0.0f32);
        // The last is quieter than a common voice's loudest moments, and may get as loud as those.
        for amplitude in [0.4, 0.2, 0.05] {
            let packets = encoded(&glide(glide_of, amplitude));
            for first in (SETTLED..SETTLED + 40).step_by(5) {
                let frames = decoded(&packets, |i| i == first || (first + 50..first + 53).contains(&i));
                let before = power(&frames[first - 1].1);
                assert!(db(before / (amplitude * amplitude / 2.0)).abs() < 1.0, "{before}");
                let before = before.max(2.0 * TARGET * TARGET);
                // Until a second after the second loss.
                for (i, (a, b)) in frames[first..first + 100].iter().enumerate() {
                    // While it goes on, a louder voice is let through at 3 dB a second.
                    let let_through = 10f32.powf(0.3 * i as f32 * 0.02);
                    plain = plain.max(power(a) / before);
                    held = held.max(power(b) / before / let_through);
                }
            }
        }
        eprintln!("{glide_of:?}: {:.1} dB, {:.1} with the guard", db(plain), db(held));
        assert!(db(held) < 5.0, "{glide_of:?}: {} dB", db(held));
        worst = worst.max(plain);
    }
    // The last bits decide how bad each case gets; that some are bad makes this a test.
    assert!(db(worst) > 10.0, "only {} dB", db(worst));
}

#[test]
fn talking_is_left_as_it_is() {
    let pause = |t: f32| if (3.0..4.5).contains(&t) { 0.0 } else { 1.0 };
    for pitch in [110.0, 140.0, 220.0] {
        let packets = encoded(&speech(pitch, pause));
        // One frame in fifty is lost, in every part of a syllable, and with the first ones of the word after the pause.
        for offset in 0..50 {
            for (i, (plain, held)) in decoded(&packets, |i| i > 50 && i % 50 == offset).iter().enumerate() {
                assert!(plain == held, "{pitch} Hz, offset {offset}: frame {i} changed");
            }
        }
    }
}

#[test]
fn who_really_gets_louder_is_let_through() {
    // 8 dB louder from 5.2 s on, where a frame is lost.
    let packets = encoded(&speech(140.0, |t| if t < 5.2 { 1.0 } else { 2.5 }));
    let frames = decoded(&packets, |i| i == 260);
    let cut = |range: std::ops::Range<usize>| {
        let cuts = frames[range]
            .iter()
            .map(|(plain, held)| db(power(plain) / power(held).max(1e-12)));
        cuts.fold(0.0, f32::max)
    };
    let (first, last) = (cut(260..310), cut(350..400));
    assert!(
        (3.0..6.5).contains(&first) && last < first - 0.5,
        "cut by {first} dB, then {last}"
    );
    // What is heard hardly tells: the normaliser would have turned the louder voice down by as much.
    let (mut without, mut with) = (Normaliser::default(), Normaliser::default());
    let heard = frames.into_iter().map(|(mut plain, mut held)| {
        without.process(&mut plain, 1);
        with.process(&mut held, 1);
        (power(&plain), power(&held))
    });
    let least = heard
        .filter(|(plain, _)| *plain > 1e-4)
        .map(|(plain, held)| db(held / plain));
    let least = least.fold(0.0, f32::min);
    eprintln!("cut by {first:.1} dB, {last:.1} two seconds later; heard at most {least:.1} dB quieter");
    assert!(least > -3.0, "{least} dB");
}

/// What the mixer gives, and how loud the mouth is every 10 ms, when `packets` come `batch` at a time and those
/// are lost of which `lost` says so.
fn heard(packets: &[Option<Vec<u8>>], batch: usize, lost: impl Fn(usize) -> bool) -> (Vec<f32>, Vec<f32>) {
    let (mut control, mut mixer) = mixer();
    let mut speaker = Speaker::new(&mut control).expect("room for a speaker");
    speaker.place(Place {
        towards: [0.0, 0.0, -1.0],
        gain: 1.0,
    });
    let mut packets = (packets.iter().enumerate())
        .filter(|(i, _)| !lost(*i))
        .filter_map(|(i, packet)| {
            let sent = (i / batch + 1) * batch;
            Some((sent as i64 * 20_000 + 1_000, i as i64, packet.clone()?))
        })
        .peekable();
    let (mut all, mut mouth) = (Vec::new(), Vec::new());
    let mut out = [0.0; RATE as usize / 100 * CHANNELS];
    for now in (0..SECONDS as i64 * 1_000_000).step_by(5_000) {
        while let Some((_, i, packet)) = packets.next_if(|(arrival, ..)| *arrival <= now) {
            speaker.push(i as u16, i * 20_000, now, packet);
        }
        speaker.fill(now, control.callback());
        if now % 10_000 == 0 {
            mouth.push(speaker.mouth().level);
            mixer.render(&mut out);
            all.extend(out.iter().step_by(CHANNELS));
        }
    }
    (all, mouth)
}

#[test]
fn a_listener_hears_no_blast() {
    // Up to three lost frames are made up. When packets come ten at a time, those after a longer gap are there before it is
    // played, and the voice goes on with them at once. And who comes near hears a whistle from its middle on.
    let cases = [(1, 1), (1, 3), (10, 6), (1, 0)];
    let check = |glide_of: [f32; 3]| {
        let packets = encoded(&glide(glide_of, 0.15));
        for (batch, gap) in cases {
            let (whole, rest) = heard(&packets, batch, |_| false);
            let powers = |sound: &[f32]| sound.chunks(FRAME).map(power).collect::<Vec<_>>();
            let whole = powers(&whole);
            let rest = rest[SETTLED * 2..].iter().copied().fold(0.0, f32::max);
            let (mut most, mut mouth) = (0.0f32, 0.0f32);
            for first in [SETTLED, SETTLED + 13, SETTLED + 22] {
                let (holed, level) = heard(&packets, batch, |i| match gap {
                    0 => i < first,
                    _ => (first..first + gap).contains(&i),
                });
                // In the first 0.4 s after the loss.
                mouth = level[first * 2..first * 2 + 40].iter().copied().fold(mouth, f32::max);
                // Against the loudest within a quarter of a second, as ears hear some pitches louder than others.
                for (i, &h) in powers(&holed).iter().enumerate().skip(first) {
                    let near = &whole[i - 12..(i + 13).min(whole.len())];
                    most = most.max(h / near.iter().fold(1e-6, |p, w| w.max(p)));
                }
            }
            let case = format!(
                "{batch} at a time, {gap} lost, {glide_of:?}: {:.1} dB, mouth {mouth} for {rest}",
                db(most)
            );
            eprintln!("{case}");
            // Of a voice heard for the first time nothing is known but what is common.
            assert!(db(most) < if gap == 0 { 7.5 } else { 5.0 }, "{case}");
            assert!(gap == 0 || mouth < rest * 1.7, "{case}");
        }
    };
    std::thread::scope(|scope| {
        GLIDES
            .map(|g| scope.spawn(move || check(g)))
            .map(|t| t.join().expect("no blast"))
    });
}
