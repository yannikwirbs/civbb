//! Fuzzes what a client does with a stranger's audio clip (ADR 0169): its Opus packets, started anywhere, looping or not, at
//! any speed, into the mixer. The input: where it starts, how it plays, then an `OpusClip` blob.
#![no_main]

use std::sync::Arc;

use civbb_audio::clip::{Clip, Player, Sound};
use civbb_audio::mixer::mixer;
use civbb_audio::spatial::Place;
use civbb_format::audio::OpusClip;
use libfuzzer_sys::fuzz_target;

/// As for a mixer that takes 10 ms at once.
const BLOCK: usize = 480;

fuzz_target!(|data: &[u8]| {
    let [start, how, blob @ ..] = data else { return };
    let Ok(clip) = OpusClip::parse(blob) else { return };
    let clip = Arc::new(Clip::new(clip.channels, clip.pre_skip, clip.samples, clip.packets()));
    let mut sound = Sound {
        looping: how & 1 == 1,
        speed: f32::from(how >> 2) / 16.0,
        gain: 1.0,
        place: Place {
            towards: [1.0, 0.0, 0.0],
            gain: 1.0,
        },
    };
    let (mut control, mut mixer) = mixer();
    let spatial = f32::from(how >> 1 & 1);
    let at = usize::from(*start) * 200;
    let mut player = Player::new(&mut control, clip, at, spatial, sound).expect("room for a source");
    for round in 0..50 {
        if round == 25 {
            sound.speed = 1.0;
        }
        player.set(sound);
        player.fill(BLOCK);
        let mut out = [0.0; BLOCK * 2];
        mixer.render(&mut out);
        assert!(out.iter().all(|s| s.abs() <= 1.0));
    }
});
