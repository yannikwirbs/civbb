//! What decoding avatars' sounds costs the thread that does it (ADR 0169), per clip playing and 10 ms of sound:
//! `cargo bench -p civbb-audio --bench clip`, on an idle PC.

use std::sync::Arc;
use std::time::Instant;

use civbb_audio::clip::{Clip, Player, Sound};
use civbb_audio::mixer::mixer;
use civbb_audio::opus::FRAME;
use civbb_audio::spatial::Place;
use civbb_audio::{CHANNELS, RATE};
use ropus::{Application, Bitrate, Channels};

/// What a device takes at once: 10 ms.
const BLOCK: usize = RATE as usize / 100;
/// Wake-ups measured.
const COUNT: usize = 1000;

/// Ten seconds of noise and tones as the compiler encodes them.
fn clip(channels: usize) -> Arc<Clip> {
    let layout = [Channels::Mono, Channels::Stereo][channels - 1];
    let mut encoder = ropus::Encoder::builder(RATE, layout, Application::Audio)
        .bitrate(Bitrate::Bits(64_000 * channels as u32))
        .build()
        .expect("encoder");
    let packets: Vec<Vec<u8>> = (0..500)
        .map(|f| {
            let frame: Vec<f32> = (0..FRAME * channels)
                .map(|i| {
                    let n = (f * FRAME + i) as u32;
                    let noise = n.wrapping_mul(2_654_435_761) as i32 as f32 / i32::MAX as f32;
                    0.05 * noise + 0.1 * (n as f32 * 0.03).sin()
                })
                .collect();
            let mut packet = vec![0; 1276];
            let n = encoder.encode_float(&frame, &mut packet).expect("encodes");
            packet.truncate(n);
            packet
        })
        .collect();
    let samples = 500 * FRAME as u32 - 312;
    Arc::new(Clip::new(
        channels as u8,
        312,
        samples,
        packets.iter().map(Vec::as_slice),
    ))
}

fn main() {
    println!("microseconds per clip and 10 ms (mean / worst of {COUNT})");
    for channels in [1, 2] {
        let clip = clip(channels);
        println!("{channels} channels, {} bytes per second of clip", clip.bytes() / 10);
        // The last goes up and down all the time, as nothing but a hostile Doppler effect does (ADR 0195).
        for (speed, swing) in [(1.0, 0.0), (1.1, 0.0), (3.0, 0.0), (2.0, 1.0)] {
            let sound = Sound {
                looping: true,
                speed,
                gain: 1.0,
                place: Place {
                    towards: [1.0, 0.0, 0.0],
                    gain: 1.0,
                },
            };
            let (mut control, mut mixer) = mixer();
            let mut player = Player::new(&mut control, clip.clone(), 0, 1.0, sound).expect("room");
            let mut out = [0.0; BLOCK * CHANNELS];
            let took: Vec<f64> = (0..COUNT)
                .map(|i| {
                    let speed = speed + swing * (i as f32 * 0.3).sin();
                    let start = Instant::now();
                    player.set(Sound { speed, ..sound });
                    player.fill(BLOCK);
                    let took = start.elapsed().as_secs_f64() * 1e6;
                    mixer.render(&mut out);
                    took
                })
                .collect();
            let mean = took.iter().sum::<f64>() / COUNT as f64;
            println!(
                "  speed {speed} +- {swing}: {mean:.0} / {:.0}",
                took.iter().copied().fold(0.0, f64::max)
            );
        }
    }
}
