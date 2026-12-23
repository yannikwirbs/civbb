//! Clips from their packets to the mixer (ADR 0169), stepped by hand: they play whole and from anywhere, loop without a gap,
//! change speed and end without a click, are at most as loud as a voice, and broken ones do no harm.

use std::f32::consts::TAU;
use std::sync::Arc;

use civbb_audio::clip::{Clip, Player, SPEEDS, Sound};
use civbb_audio::level::{Limiter, TARGET};
use civbb_audio::mixer::{Control, Mixer, mixer};
use civbb_audio::opus::{FRAME, power};
use civbb_audio::spatial::Place;
use civbb_audio::{CHANNELS, RATE};
use ropus::{Application, Bitrate, Channels};

/// What a device takes at once: 10 ms.
const BLOCK: usize = RATE as usize / 100;
/// From a clip's first frame to the output: the resampler's and the limiter's delay.
const DELAY: usize = 16 + Limiter::DELAY;

const PLAIN: Sound = Sound {
    looping: false,
    speed: 1.0,
    gain: 1.0,
    place: Place {
        towards: [0.0, 0.0, -1.0],
        gain: 1.0,
    },
};

/// `samples` as the compiler encodes them.
fn encode(samples: &[f32], channels: usize) -> Arc<Clip> {
    let layout = [Channels::Mono, Channels::Stereo][channels - 1];
    let mut encoder = ropus::Encoder::builder(RATE, layout, Application::Audio)
        .bitrate(Bitrate::Bits(64_000 * channels as u32))
        .build()
        .expect("encoder");
    let skip = encoder.lookahead() as usize;
    let frames = samples.len() / channels;
    let mut padded = samples.to_vec();
    padded.resize((skip + frames).div_ceil(FRAME) * FRAME * channels, 0.0);
    let packets: Vec<Vec<u8>> = (padded.chunks(FRAME * channels))
        .map(|frame| {
            let mut packet = vec![0; 1276];
            let n = encoder.encode_float(frame, &mut packet).expect("encodes");
            packet.truncate(n);
            packet
        })
        .collect();
    let packets = packets.iter().map(Vec::as_slice);
    Arc::new(Clip::new(channels as u8, skip as u16, frames as u32, packets))
}

fn tone(hertz: f32, level: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| level * (TAU * hertz * i as f32 / RATE as f32).sin())
        .collect()
}

fn play(control: &mut Control, clip: &Arc<Clip>, at: usize, sound: Sound) -> Player {
    Player::new(control, clip.clone(), at, 0.0, sound).expect("room for a source")
}

/// Fills `player` and renders 10 ms, `blocks` times; what the left ear hears.
fn hear(player: &mut Player, mixer: &mut Mixer, blocks: usize) -> Vec<f32> {
    let mut heard = Vec::new();
    for _ in 0..blocks {
        player.fill(BLOCK);
        let mut out = [0.0; BLOCK * CHANNELS];
        mixer.render(&mut out);
        heard.extend(out.iter().step_by(CHANNELS));
    }
    heard
}

/// How far `heard` is from `sound`, in dB below it.
fn likeness(heard: &[f32], sound: &[f32]) -> f32 {
    let off: Vec<f32> = heard.iter().zip(sound).map(|(a, b)| a - b).collect();
    10.0 * (power(sound) / power(&off)).log10()
}

/// The sharpest bend: a click is one that no low tone has, not even with the codec's noise on it ([`steady`]).
fn sharpest(heard: &[f32]) -> f32 {
    (heard.windows(3))
        .map(|w| (w[0] - 2.0 * w[1] + w[2]).abs())
        .fold(0.0, f32::max)
}

/// The sharpest bend of a tone of `hertz` out of the codec that nothing happens to.
fn steady(hertz: f32) -> f32 {
    let clip = encode(&tone(hertz, 0.1, 48_000), 1);
    let (mut control, mut mixer) = mixer();
    let mut player = play(&mut control, &clip, 0, PLAIN);
    sharpest(&hear(&mut player, &mut mixer, 90)[2_000..])
}

#[test]
fn a_clip_plays_from_its_first_to_its_last_sample() {
    // Ends in full swing, so that a missing end shows.
    let sound = tone(330.0, 0.1, 10_000);
    let clip = encode(&sound, 1);
    let (mut control, mut mixer) = mixer();
    let mut player = play(&mut control, &clip, 0, PLAIN);
    let heard = hear(&mut player, &mut mixer, 30);
    assert!(!player.fill(BLOCK));
    let like = likeness(&heard[DELAY..], &sound);
    let after = power(&heard[DELAY + sound.len() + 32..]).sqrt();
    eprintln!("{like:.1} dB alike, {after:.6} after the end");
    assert!(like > 25.0 && after < 1e-4);
    drop(player);
    mixer.render(&mut [0.0; BLOCK * CHANNELS]);
    assert_eq!(mixer.sources(), 0);
}

#[test]
fn a_clip_goes_on_from_the_middle_and_is_faded_in() {
    let sound = tone(330.0, 0.1, 48_000);
    let clip = encode(&sound, 1);
    for at in [2_000, 5_000, 30_001] {
        let (mut control, mut mixer) = mixer();
        let mut player = play(&mut control, &clip, at, PLAIN);
        let mut heard = Vec::new();
        for _ in 0..20 {
            player.set(PLAIN);
            heard.extend(hear(&mut player, &mut mixer, 1));
        }
        // The codec's settling takes a wake-up in which nothing is heard.
        let begins = heard.iter().position(|s| *s != 0.0).expect("sound");
        let from = begins / BLOCK * BLOCK + BLOCK;
        let late = (0..3).map(|n| n * BLOCK).max_by(|&a, &b| {
            let like = |late: usize| likeness(&heard[from..][..4000], &sound[at + from - DELAY - late..]);
            like(a).total_cmp(&like(b))
        });
        let late = late.expect("delays");
        let like = likeness(&heard[from..][..4000], &sound[at + from - DELAY - late..]);
        eprintln!("from {at}: {like:.1} dB alike, {late} late");
        assert!(like > 25.0, "from {at}: {like}");
        assert!(sharpest(&heard) < 1.5 * steady(330.0), "a click from {at}");
    }
}

#[test]
fn loops_have_no_gap() {
    // 33 whole periods: at the seam a gap or a jump would show.
    let once = tone(330.0, 0.1, 4_800);
    for channels in [1, 2] {
        let interleaved: Vec<f32> = once.iter().flat_map(|s| vec![*s; channels]).collect();
        let clip = encode(&interleaved, channels);
        let (mut control, mut mixer) = mixer();
        let looping = Sound { looping: true, ..PLAIN };
        let mut player = play(&mut control, &clip, 0, looping);
        let heard = hear(&mut player, &mut mixer, 100);
        let like = likeness(&heard[DELAY..], &once.repeat(9));
        assert!(like > 30.0, "{channels} channels: {like}");
        // Not looping any more, it ends with this time through.
        player.set(PLAIN);
        let heard = hear(&mut player, &mut mixer, 40);
        assert!(!player.fill(BLOCK) && power(&heard[heard.len() - BLOCK..]) < 1e-8);
    }
}

#[test]
fn stereo_stays_stereo_unless_placed() {
    let (left, right) = (tone(330.0, 0.1, 24_000), tone(550.0, 0.05, 24_000));
    let both: Vec<f32> = left.iter().zip(&right).flat_map(|(l, r)| [*l, *r]).collect();
    let clip = encode(&both, 2);
    let render = |spatial: f32| {
        let (mut control, mut mixer) = mixer();
        let mut player = Player::new(&mut control, clip.clone(), 0, spatial, PLAIN).expect("room");
        let mut out = vec![0.0; 40 * BLOCK * CHANNELS];
        for block in out.chunks_mut(BLOCK * CHANNELS) {
            player.fill(BLOCK);
            mixer.render(block);
        }
        [0, 1].map(|c| out[c..].iter().step_by(CHANNELS).copied().collect::<Vec<f32>>())
    };
    let [l, r] = render(0.0);
    assert!(likeness(&l[DELAY..], &left[..18_000]) > 20.0);
    assert!(likeness(&r[DELAY..], &right[..18_000]) > 15.0);
    let [l, r] = render(1.0);
    assert!(likeness(&l, &r) > 60.0, "straight ahead both ears hear the same");
}

#[test]
fn speed_changes_length_and_pitch_without_a_click() {
    let clip = encode(&tone(300.0, 0.1, 48_000), 1);
    // Upwards through both, so that the codec's noise does not count.
    let crossings = |heard: &[f32]| {
        let far: Vec<f32> = heard.iter().copied().filter(|s| s.abs() > 0.02).collect();
        far.windows(2).filter(|w| w[0] < 0.0 && w[1] > 0.0).count()
    };
    for (speed, low, high) in [(0.5, 73, 77), (1.0, 147, 153), (2.0, 295, 305), (3.0, 440, 460)] {
        let (mut control, mut mixer) = mixer();
        let sound = Sound {
            speed,
            looping: true,
            ..PLAIN
        };
        let mut player = play(&mut control, &clip, 0, sound);
        let count = crossings(&hear(&mut player, &mut mixer, 50));
        assert!((low..=high).contains(&count), "speed {speed}: {count} in half a second");
    }
    let (mut control, mut mixer) = mixer();
    let mut player = play(&mut control, &clip, 0, PLAIN);
    let mut heard = hear(&mut player, &mut mixer, 10);
    player.set(Sound { speed: 1.5, ..PLAIN });
    heard.extend(hear(&mut player, &mut mixer, 30));
    let bends = sharpest(&heard[500..]);
    // The wave goes on where it was, only steeper.
    let steeper = 0.5 * TAU * 300.0 / RATE as f32 * 0.1;
    assert!(bends < 1.2 * steeper, "{bends} against {steeper}");
}

#[test]
fn stopped_a_clip_fades_out() {
    let clip = encode(&tone(200.0, 0.1, 48_000), 1);
    let (mut control, mut mixer) = mixer();
    let mut player = play(&mut control, &clip, 0, PLAIN);
    let mut heard = hear(&mut player, &mut mixer, 10);
    let source = player.into_source();
    source.set_gain(0.0);
    for _ in 0..8 {
        let mut out = [0.0; BLOCK * CHANNELS];
        mixer.render(&mut out);
        heard.extend(out.iter().step_by(CHANNELS));
    }
    assert_eq!(source.queued(), 0);
    let (bends, highest) = (sharpest(&heard[500..]), steady(200.0));
    assert!(bends < 1.5 * highest, "{bends} against {highest}");
    assert_eq!(power(&heard[11 * BLOCK + DELAY..]), 0.0);
}

#[test]
fn no_clip_is_louder_than_a_voice() {
    // Full scale from the first sample, bursts of it out of silence, and quiet sound, which stays as it is.
    let full: Vec<f32> = tone(200.0, 1.0, 48_000).iter().map(|s| s.signum() * 0.99).collect();
    let bursts: Vec<f32> = (full.iter().enumerate())
        .map(|(i, s)| if i / 960 % 10 == 5 { *s } else { 0.0 })
        .collect();
    // Each packet is within the loudness; a burst across two of them has up to 3 dB more.
    for (name, sound, least, most) in [("full", &full, 0.08, 1.05), ("bursts", &bursts, 0.05, 1.42)] {
        let clip = encode(sound, 1);
        let (mut control, mut mixer) = mixer();
        let mut player = play(&mut control, &clip, 0, PLAIN);
        let heard = hear(&mut player, &mut mixer, 90);
        let loudest = (heard.chunks(FRAME)).map(|c| power(c).sqrt()).fold(0.0, f32::max);
        eprintln!("{name}: {loudest:.3} RMS");
        assert!((least..TARGET * most).contains(&loudest), "{name}: {loudest}");
    }
    let quiet = tone(200.0, 0.05, 24_000);
    let (mut control, mut mixer) = mixer();
    let heard = hear(&mut play(&mut control, &encode(&quiet, 1), 0, PLAIN), &mut mixer, 40);
    assert!(likeness(&heard[DELAY..], &quiet[..18_000]) > 20.0);
}

#[test]
fn broken_clips_do_no_harm() {
    let mut seed = 1u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let place = Place {
        towards: [f32::NAN; 3],
        gain: 1.0,
    };
    for round in 0..200 {
        let packets: Vec<Vec<u8>> = (0..random() % 12)
            .map(|_| (0..random() % 200).map(|_| random() as u8).collect())
            .collect();
        let lengths = [0, 1, 959, 4_000, u32::MAX];
        let clip = Arc::new(Clip::new(
            1 + (round % 2) as u8,
            random() as u16 % 5_000,
            lengths[round % 5],
            packets.iter().map(Vec::as_slice),
        ));
        let sound = Sound {
            looping: round % 3 > 0,
            speed: [0.0, 1.0, -1.0, f32::INFINITY, 1e-30, SPEEDS[1]][round % 6],
            gain: 1.0,
            place,
        };
        let (mut control, mut mixer) = mixer();
        let mut player = play(&mut control, &clip, random() as usize % 6_000, sound);
        player.set(sound);
        assert!(hear(&mut player, &mut mixer, 20).iter().all(|s| s.is_finite()));
    }
}
