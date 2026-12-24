//! What the microphone goes through (ADR 0187), on generated sounds: noise and echo are taken out by a stated number of dB
//! while the voice stays, also when both sides talk, the clocks drift or a device changes; quiet voices are raised to where
//! the listener's normaliser leaves them alone; and with everything off nothing changes.

mod made;

use civbb_audio::capture;
use civbb_audio::device::{Microphone, Output};
use civbb_audio::level::Normaliser;
use civbb_audio::mixer::{Spec, mixer};
use civbb_audio::opus::FRAME;
use civbb_audio::process::{Parts, Processor};
use civbb_audio::{CHANNELS, RATE};
use made::{level, random, rms, voice};

const SECOND: usize = RATE as usize;
/// What an output device takes at once: 10 ms.
const BLOCK: usize = SECOND / 100;

const ECHO: Parts = Parts {
    echo: true,
    ..Parts::NONE
};
const NOISE: Parts = Parts {
    noise: true,
    ..Parts::NONE
};
const GAIN: Parts = Parts {
    gain: true,
    ..Parts::NONE
};

fn db(ratio: f32) -> f32 {
    20.0 * ratio.max(1e-9).log10()
}

fn add(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| a + b).collect()
}

fn white(samples: usize, seed: u32) -> Vec<f32> {
    let mut random = random(seed);
    (0..samples).map(|_| random() * 2.0 - 1.0).collect()
}

/// A PC's fan: a rumble below 300 Hz and a hum of 100 Hz.
fn fan(samples: usize) -> Vec<f32> {
    let mut low = 0.0;
    let sound = white(samples, 5).into_iter().enumerate().map(|(i, s)| {
        low += (s - low) * 0.038;
        low + 0.01 * (std::f32::consts::TAU * 100.0 * i as f32 / RATE as f32).sin()
    });
    sound.collect()
}

/// Someone typing, six to nine keys a second: clicks that ring at 2.5 kHz.
fn typing(samples: usize) -> Vec<f32> {
    let (mut random, noise, mut sound) = (random(9), white(samples, 8), vec![0.0; samples]);
    let mut at = 3000;
    while at + 2000 < samples {
        for i in 0..2000 {
            let ring = (std::f32::consts::TAU * 2500.0 * i as f32 / RATE as f32).sin();
            sound[at + i] += (noise[at + i] + ring) * (-(i as f32) / 200.0).exp();
        }
        at += 5000 + (random() * 3000.0) as usize;
    }
    sound
}

fn process(processor: &mut Processor, sound: &[f32]) -> Vec<f32> {
    let mut out = sound.to_vec();
    out.as_chunks_mut::<FRAME>()
        .0
        .iter_mut()
        .for_each(|f| processor.process(f));
    out
}

/// How many samples `out` is behind `voice`, at most 40 ms.
fn behind(voice: &[f32], out: &[f32]) -> usize {
    let alike = |lag: usize| -> f32 {
        let at = 4 * SECOND..7 * SECOND;
        at.step_by(3).map(|i| voice[i] * out[i + lag]).sum()
    };
    (0..2 * FRAME)
        .map(|lag| (lag, alike(lag)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("lags")
        .0
}

/// The frames of 20 ms from second `from` on in which `voice` talks, or in which it has been quiet for 100 ms.
fn frames(voice: &[f32], from: usize, talks: bool) -> impl Fn(usize) -> bool {
    let whole = rms(voice);
    let loud: Vec<f32> = voice.chunks(FRAME).map(rms).collect();
    move |i| {
        i * FRAME >= from * SECOND
            && i + 2 < loud.len()
            && if talks {
                loud[i] > whole * 0.5
            } else {
                loud[i - 5..i + 2].iter().all(|l| *l < whole * 0.02)
            }
    }
}

/// The level of `sound`, which is `lag` samples late, in the frames chosen, in dBFS; how many there were.
fn within(sound: &[f32], lag: usize, chosen: impl Fn(usize) -> bool) -> (f32, usize) {
    let whole = (sound.len() - lag) / FRAME;
    let squares: Vec<f32> = (0..whole)
        .filter(|i| chosen(*i))
        .map(|i| rms(&sound[i * FRAME + lag..][..FRAME]).powi(2))
        .collect();
    let mean = squares.iter().sum::<f32>() / squares.len().max(1) as f32;
    (db(mean.sqrt()), squares.len())
}

#[test]
fn noise_goes_and_the_voice_stays() {
    for (pitch, seed) in [(115.0, 77), (210.0, 99)] {
        let said = voice(15, pitch, seed);
        // Every noise at -42 dBFS, 20 dB below the voice, and by how much it has to fall in the voice's pauses.
        let noises = [
            ("hiss", white(said.len(), 3), 18.0),
            ("fan", fan(said.len()), 18.0),
            ("typing", typing(said.len()), 5.0),
        ];
        for (name, noise, least) in noises {
            let heard = add(&said, &level(noise, -42.0));
            let out = process(&mut Processor::new(NOISE), &heard);
            let lag = behind(&said, &out);
            let (pauses, talk) = (frames(&said, 2, false), frames(&said, 2, true));
            let less = within(&heard, 0, &pauses).0 - within(&out, lag, &pauses).0;
            let (kept, count) = within(&out, lag, &talk);
            let kept = kept - within(&said, 0, &talk).0;
            eprintln!("{pitch} Hz, {name}: noise {less:.1} dB less, voice {kept:+.2} dB, {lag} samples late");
            assert!(count > 200 && lag <= BLOCK, "{count} frames, {lag} samples");
            assert!(less > least, "{name}: only {less} dB less");
            assert!(kept.abs() < 1.0, "{name}: the voice is {kept} dB off");
        }
    }
}

/// How sound gets from the speakers to the microphone.
#[derive(Clone, Copy)]
struct Way {
    /// How much later than given to the device it is recorded, in ms, before and after the tenth second.
    late: [usize; 2],
    /// By how many millionths the output's clock is faster than the microphone's.
    drift: f64,
    /// The level the echo of a voice arrives with, in dBFS; `None`: headphones.
    echo: Option<f32>,
}

const DESK: Way = Way {
    late: [60; 2],
    drift: 0.0,
    echo: Some(-32.0),
};

/// What a microphone in a room records of `played`, left and right from a speaker each: the direct sound and 150 reflections
/// of each within 150 ms.
fn room(played: &[[f32; 2]], way: Way) -> Vec<f32> {
    let Some(echo) = way.echo else {
        return vec![0.0; played.len()];
    };
    let mut random = random(11);
    let paths: Vec<(usize, [f32; 2])> = (0..150)
        .map(|i| {
            let at = if i == 0 { 0.0 } else { random() * 7200.0 };
            let strength = if i == 0 { 1.0 } else { 0.25 * (-at / 2000.0).exp() };
            let mut side = || if i == 0 { 1.0 } else { (random() * 2.0 - 1.0) * strength };
            (at as usize, [side(), side()])
        })
        .collect();
    let sound = |i: usize| -> f32 {
        let paths = paths.iter().filter(|(late, _)| *late <= i);
        paths
            .map(|(late, [l, r])| played[i - late][0] * l + played[i - late][1] * r)
            .sum()
    };
    let sound: Vec<f32> = (0..played.len()).map(sound).collect();
    let recorded = (0..sound.len()).map(|i| {
        let late = way.late[usize::from(i >= 10 * SECOND)] * SECOND / 1000;
        let at = i as f64 * (1.0 + way.drift * 1e-6) - late as f64;
        if at < 0.0 {
            return 0.0;
        }
        let (k, part) = (at as usize, at.fract() as f32);
        let next = sound.get(k + 1).copied().unwrap_or_default();
        sound[k] + (next - sound[k]) * part
    });
    level(recorded.collect(), echo)
}

/// The parts that are on for most players, before the gain, which would hide what is measured.
const BOTH: Parts = Parts {
    echo: true,
    noise: true,
    gain: false,
};

/// The others' voice `played` through the mixer and the speakers, while `said` is said into the microphone: the echo alone,
/// what the microphone records, and what is left of it. Devices and threads hand sound over in bursts, as they do.
fn talk(parts: Parts, played: &[f32], said: &[f32], way: Way) -> [Vec<f32>; 3] {
    let (mut control, mut mixer) = mixer();
    let spec = Spec {
        stereo: false,
        normalise: true,
        spatial: 0.0,
        capacity: BLOCK,
    };
    let mut source = control.add(spec, 1.0).expect("room for a source");
    let (mut given, mut references) = (Vec::new(), Vec::new());
    for block in played.as_chunks::<BLOCK>().0 {
        source.push(block);
        let mut out = [0.0; BLOCK * CHANNELS];
        mixer.render(&mut out);
        given.extend_from_slice(out.as_chunks::<CHANNELS>().0);
        let mut reference = Vec::new();
        control.played(&mut reference);
        let both: Vec<f32> = (out.as_chunks::<CHANNELS>().0.iter().map(|[l, r]| (l + r) / 2.0)).collect();
        assert_eq!(reference, both, "all that was played, left and right in one");
        references.push(reference);
    }
    let echo = room(&given, way);
    let recorded = add(&add(&echo, said), &level(white(said.len(), 4), -70.0));
    let (mut processor, mut random) = (Processor::new(parts), random(21));
    let (mut out, mut references) = (recorded.clone(), references.into_iter().enumerate().peekable());
    for (n, frame) in out.as_chunks_mut::<FRAME>().0.iter_mut().enumerate() {
        if n == 10 * SECOND / FRAME && way.late[0] != way.late[1] {
            processor.restart();
        }
        // Now and then the thread wakes after the next block or two were played, too.
        let more = if random() < 0.1 { random() * 2.99 } else { 0.0 };
        let until = ((n + 1) * FRAME) as f64 * (1.0 + way.drift * 1e-6) / BLOCK as f64 + f64::from(more);
        while let Some((_, reference)) = references.next_if(|(i, _)| ((i + 1) as f64) <= until) {
            processor.played(&reference);
        }
        processor.process(frame);
    }
    [echo, recorded, out]
}

#[test]
fn the_others_voices_do_not_go_back_to_them() {
    let others = voice(18, 210.0, 8);
    let silence = vec![0.0; others.len()];
    let ways = [
        ("desk speakers", DESK),
        (
            "loud ones",
            Way {
                echo: Some(-18.0),
                ..DESK
            },
        ),
        ("a fast output", Way { drift: 50.0, ..DESK }),
        ("a slow output", Way { drift: -50.0, ..DESK }),
        // Beyond some 50 millionths the canceller loses track for a second or two now and then.
        ("a very fast output", Way { drift: 100.0, ..DESK }),
        (
            "a later device",
            Way {
                late: [60, 150],
                ..DESK
            },
        ),
        (
            "an earlier device",
            Way {
                late: [150, 60],
                ..DESK
            },
        ),
    ];
    for (name, way) in ways {
        for parts in [ECHO, BOTH] {
            let [echo, _, left] = talk(parts, &others, &silence, way);
            // The echo's level over what is left while it sounds, from second to second.
            let less = |from: usize, to: usize| {
                let talks = frames(&echo, from, true);
                let within = |sound| within(sound, 0, |i| i * FRAME < to * SECOND && talks(i)).0;
                within(&echo) - within(&left)
            };
            let (start, settled, new, end) = (less(1, 3), less(4, 10), less(10, 12), less(14, 18));
            eprintln!(
                "{name}, noise {}: echo {start:.0} dB less from 1 to 3 s, {settled:.0} to 10 s, {new:.0} to 12 s, {end:.0} from 14 s on",
                parts.noise
            );
            let least = if way.drift.abs() > 50.0 { 8.0 } else { 15.0 };
            // Four seconds after it began or changed devices it has settled.
            assert!(settled > least && end > least, "{name}: {settled} dB, {end} dB");
            assert!(start > 6.0 && new > 6.0, "{name}: {start} dB, {new} dB");
        }
    }
    // Without the canceller the echo goes through the noise suppressor: it is a voice.
    let [echo, _, left] = talk(NOISE, &others, &silence, DESK);
    let talks = frames(&echo, 4, true);
    let less = within(&echo, 0, &talks).0 - within(&left, BLOCK, &talks).0;
    eprintln!("without: {less:.1} dB less");
    assert!(less < 6.0, "{less} dB");
}

#[test]
fn a_voice_stays_while_the_others_talk() {
    let (others, said) = (voice(20, 210.0, 8), voice(20, 115.0, 7));
    // How loud the echo is under a voice of -22 dBFS, and how much of the voice may be lost while both talk.
    for (name, echo, most) in [
        ("headphones", None, 2.0),
        ("desk speakers", Some(-32.0), 4.0),
        ("loud ones", Some(-22.0), 8.0),
    ] {
        let [echo, recorded, out] = talk(BOTH, &others, &said, Way { echo, ..DESK });
        let lag = behind(&said, &out);
        let (talk, pauses) = (frames(&said, 8, true), frames(&said, 8, false));
        let others = frames(&others, 8, true);
        // The echo comes 60 ms after what is played.
        let both = |i: usize| talk(i) && others(i - 3);
        let (kept, count) = within(&out, lag, both);
        let lost = within(&said, 0, both).0 - kept;
        let only = |i: usize| pauses(i) && others(i - 3);
        let less = within(&recorded, 0, only).0 - within(&out, lag, only).0;
        eprintln!(
            "{name}: while both talk the voice loses {lost:.1} dB ({count} frames), in its pauses the echo {less:.0} dB, \
             {lag} samples late"
        );
        assert!(count > 100 && lag <= FRAME, "{count} frames, {lag} samples");
        assert!(lost < most, "{name}: {lost} dB lost");
        assert!(rms(&echo) == 0.0 || less > 20.0, "{name}: echo only {less} dB less");
    }
}

#[test]
fn quiet_voices_are_raised_and_loud_ones_left() {
    // How loud the voice is, and the range it is sent in once it is settled.
    for (loud, sent) in [
        (-14.0, -16.0..-12.0),
        (-22.0, -25.0..-19.0),
        (-35.0, -29.0..-19.0),
        (-50.0, -29.0..-19.0),
    ] {
        let said = level(voice(25, 115.0, 77), loud);
        let recorded = add(&said, &level(white(said.len(), 4), -65.0));
        let parts = Parts {
            echo: false,
            ..Parts::default()
        };
        let out = process(&mut Processor::new(parts), &recorded);
        // What the listener's normaliser makes of it, and how much that had to do.
        let mut heard = out.clone();
        Normaliser::default().process(&mut heard, 1);
        let (talk, pauses) = (frames(&said, 15, true), frames(&said, 15, false));
        let [out, heard] = [&out, &heard].map(|s| [within(s, BLOCK, &talk).0, within(s, BLOCK, &pauses).0]);
        eprintln!(
            "{loud} dBFS: sent at {:.1}, heard at {:.1}, pauses at {:.0}",
            out[0], heard[0], heard[1]
        );
        assert!(sent.contains(&out[0]), "{loud}: sent at {} dBFS", out[0]);
        assert!((-25.0..-18.0).contains(&heard[0]), "{loud}: heard at {} dBFS", heard[0]);
        assert!(heard[1] < -50.0, "{loud}: pauses at {} dBFS", heard[1]);
    }
    // A room without a voice is not raised, not even with its noise left in.
    let room = level(white(10 * SECOND, 4), -45.0);
    let out = process(&mut Processor::new(GAIN), &room);
    let raised = db(rms(&out[5 * SECOND..]) / rms(&room));
    assert!(raised < 1.0, "raised by {raised} dB");
}

#[test]
fn what_is_off_changes_nothing() {
    let said = voice(2, 115.0, 77);
    let mut processor = Processor::new(Parts::NONE);
    processor.played(&said);
    assert_eq!(process(&mut processor, &said), said);
    // Parts switch while it runs, one by one.
    processor.set(Parts::default());
    assert_eq!(processor.parts(), Parts::default());
    assert_ne!(process(&mut processor, &said), said);
    processor.set(GAIN);
    assert_eq!(processor.parts(), GAIN);
    processor.set(Parts::NONE);
    assert_eq!(process(&mut processor, &said), said);
}

#[test]
fn a_broken_sample_is_silence() {
    let said = voice(6, 115.0, 77);
    let mut broken = said.clone();
    broken[SECOND] = f32::NAN;
    broken[SECOND + 1] = f32::INFINITY;
    broken[SECOND + 2] = 1e30;
    let mut processor = Processor::new(Parts::default());
    let out = process(&mut processor, &broken);
    assert!(out.iter().all(|s| s.is_finite()));
    let level = db(rms(&out[2 * SECOND..]) / rms(&said[2 * SECOND..]));
    assert!(level.abs() < 6.0, "{level} dB");
}

/// One channel of 16 bits at 48 kHz.
fn write_wav(path: &std::path::Path, sound: &[f32]) {
    let bytes = sound.len() as u32 * 2;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend(bytes.to_le_bytes());
    file.extend(sound.iter().flat_map(|s| ((s * 32767.0) as i16).to_le_bytes()));
    std::fs::write(path, file).expect("the file is written");
}

/// `cargo test --release -p civbb-audio --test process by_hand -- --ignored --nocapture`: records the default microphone for 25 s,
/// from the tenth on with a generated voice on the speakers, and writes what it gave and what would be sent to
/// `scratch/microphone-before.wav` and `-after.wav`, to be listened to.
#[test]
#[ignore = "records the microphone, plays a voice and writes both to files"]
fn by_hand() {
    let (mut control, mixer) = mixer();
    let _output = Output::start(mixer, |line| eprintln!("{line}")).expect("a thread");
    let (framer, mut frames) = capture::frames();
    let _microphone = Microphone::start(framer, None, |line| eprintln!("{line}")).expect("a thread");
    let spec = Spec {
        stereo: false,
        normalise: true,
        spatial: 0.0,
        capacity: 16 * SECOND,
    };
    let mut source = control.add(spec, 1.0).expect("room for a source");
    let others = voice(15, 210.0, 8);
    let mut processor = Processor::new(Parts::default());
    let (mut before, mut after, mut played) = (Vec::new(), Vec::new(), Vec::new());
    let start = std::time::Instant::now();
    eprintln!("speak now, and type; from 10 s on a voice plays, stay quiet until 18 s, then speak again");
    while before.len() < 25 * SECOND {
        assert!(start.elapsed().as_secs() < 40, "the microphone gives too little");
        if before.len() >= 10 * SECOND && source.queued() == 0 && before.len() < 11 * SECOND {
            source.push(&others);
        }
        played.clear();
        control.played(&mut played);
        processor.played(&played);
        while let Some(mut frame) = frames.pop() {
            before.extend(frame.samples);
            processor.process(&mut frame.samples);
            after.extend(frame.samples);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let echo = |sound: &[f32]| db(rms(&sound[14 * SECOND..18 * SECOND]));
    eprintln!(
        "from 14 to 18 s: {:.0} dBFS before, {:.0} after",
        echo(&before),
        echo(&after)
    );
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scratch");
    std::fs::create_dir_all(&folder).expect("the folder is made");
    for (name, sound) in [("before", before), ("after", after)] {
        write_wav(&folder.join(format!("microphone-{name}.wav")), &sound);
    }
}
