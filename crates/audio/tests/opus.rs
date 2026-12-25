//! Opus for voices (ADR 0161): a voice comes back at a voice's bitrate, silence sends nothing, a lost packet is concealed,
//! and no packet, however broken, panics or gets out of bounds.

use crate::made;
use std::f32::consts::TAU;

use civbb_audio::RATE;
use civbb_audio::opus::{Decoder, Encoder, FRAME, MAX_PACKET, power};

/// Something like speech: four syllables a second of a buzzing 140 Hz voice, over a noise floor at -66 dBFS; `talking`
/// says when.
fn voice(seconds: f32, talking: impl Fn(f32) -> bool) -> Vec<[f32; FRAME]> {
    let mut noise = 1u32;
    let samples: Vec<f32> = (0..(seconds * RATE as f32) as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = (noise >> 16) as f32 / 65536.0 - 0.5;
            let buzz: f32 = (1..20)
                .map(|k| (TAU * 140.0 * k as f32 * t).sin() / k as f32)
                .sum::<f32>();
            let syllable = (TAU * 2.0 * t).sin().powi(2);
            hiss * 0.0017 + if talking(t) { buzz * syllable * 0.15 } else { 0.0 }
        })
        .collect();
    samples.as_chunks().0.to_vec()
}

#[test]
fn a_voice_comes_back_and_silence_sends_nothing() {
    // Two seconds of talking, three of silence, one of talking.
    let frames = voice(6.0, |t| !(2.0..5.0).contains(&t));
    let (mut encoder, mut decoder) = (Encoder::default(), Decoder::default());
    let (mut packets, mut powers) = (Vec::new(), Vec::new());
    for frame in &frames {
        let packet = encoder.encode(frame).map(<[u8]>::to_vec);
        let mut out = [0.0; FRAME];
        if let Some(p) = &packet {
            assert!(decoder.decode(Some(p), &mut out));
        }
        powers.push(power(&out));
        packets.push(packet.map_or(0, |p| p.len()));
    }
    let rate = packets[..100].iter().sum::<usize>() as f32 * 8.0 / 2.0;
    eprintln!("{rate} bit/s, packets {packets:?}");
    assert!((16_000.0..36_000.0).contains(&rate), "{rate} bit/s");
    let mean = |r: std::ops::Range<usize>, of: &dyn Fn(usize) -> f32| r.clone().map(of).sum::<f32>() / r.len() as f32;
    let (sent, heard) = (mean(10..100, &|i| power(&frames[i])), mean(10..100, &|i| powers[i]));
    assert!((heard / sent - 1.0).abs() < 0.3, "power {heard} of {sent}");
    // The encoder is sure of the silence after 200 ms and some; from then on not a packet, though a few refreshes were due.
    assert_eq!(packets[125..250], [0; 125]);
    // The first word after the pause is there from its first frames.
    assert!(packets[253..].iter().all(|&n| n > 0), "{:?}", &packets[250..]);
}

#[test]
fn a_lost_packet_is_concealed_and_fades() {
    let frames = voice(1.0, |_| true);
    let (mut encoder, mut decoder) = (Encoder::default(), Decoder::default());
    let mut out = [0.0; FRAME];
    for frame in &frames[..31] {
        decoder.decode(encoder.encode(frame), &mut out);
    }
    let before = power(&out);
    assert!(!decoder.decode(None, &mut out));
    let first = power(&out);
    assert!(first > before / 10.0, "{first} after {before}");
    for _ in 0..50 {
        decoder.decode(None, &mut out);
    }
    assert!(power(&out) < before / 1000.0, "{} still", power(&out));
}

#[test]
fn broken_packets_do_no_harm() {
    let good: Vec<Vec<u8>> = {
        let mut encoder = Encoder::default();
        let frames = voice(2.0, |_| true);
        (frames.iter())
            .filter_map(|f| encoder.encode(f).map(<[u8]>::to_vec))
            .collect()
    };
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let mut decoder = Decoder::default();
    let mut refused = 0;
    for i in 0..10_000 {
        let mut packet = good[random(good.len())].clone();
        match random(4) {
            0 => (0..=random(8)).for_each(|_| {
                let at = random(packet.len());
                packet[at] ^= 1 << random(8);
            }),
            1 => packet.truncate(1 + random(packet.len())),
            2 => packet = (0..=random(MAX_PACKET)).map(|_| random(256) as u8).collect(),
            // Another mode, frame length or count of frames.
            _ => packet[0] = random(256) as u8,
        }
        let mut out = [f32::NAN; FRAME];
        refused += usize::from(!decoder.decode(Some(&packet), &mut out));
        assert!(out.iter().all(|s| s.abs() <= 1.0), "packet {i}: {packet:?}");
    }
    assert!((1_000..9_000).contains(&refused), "{refused} refused");
    // It still decodes a voice.
    let mut out = [0.0; FRAME];
    let heard: f32 = (good.iter())
        .map(|p| {
            assert!(decoder.decode(Some(p), &mut out));
            power(&out)
        })
        .sum();
    assert!(heard / good.len() as f32 > 1e-4, "{heard}");
}

#[test]
fn a_voice_recovers_from_losses_at_a_pinned_bitrate() {
    let (mut bytes, mut frames, mut wrong, mut right) = (0, 0, 0.0, 0.0);
    for (pitch, seed) in [(100.0, 1), (130.0, 2), (180.0, 3), (220.0, 4), (260.0, 5), (115.0, 6)] {
        let sound = made::voice(20, pitch, seed);
        let mut encoder = Encoder::default();
        let (mut all, mut lossy) = (Decoder::default(), Decoder::default());
        for (i, frame) in sound.as_chunks().0.iter().enumerate() {
            let packet = encoder.encode(frame);
            let (mut whole, mut out) = ([0.0; FRAME], [0.0; FRAME]);
            all.decode(packet, &mut whole);
            // Two in a hundred are lost; the eight after each say how fast the voice is itself again.
            lossy.decode(packet.filter(|_| i % 50 != 0), &mut out);
            if (1..=8).contains(&(i % 50)) {
                right += power(&whole);
                wrong += power(&std::array::from_fn::<_, FRAME, _>(|k| out[k] - whole[k]));
            }
            bytes += packet.map_or(0, <[u8]>::len);
            frames += 1;
        }
    }
    let rate = bytes as f32 * 8.0 * 50.0 / frames as f32;
    let off = 10.0 * (right / wrong).log10();
    eprintln!("{rate} bit/s, after a loss {off} dB between the voice and what is wrong");
    // Told to expect no loss: 23,400 bit/s.
    assert!((23_000.0..25_000.0).contains(&rate), "{rate} bit/s");
    assert!(off > 8.5, "{off} dB");
}
