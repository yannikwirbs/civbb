//! What the audio callback costs per 10 ms (#223, ADR 0165): voices that are only mixed, heard from a place, and heard from
//! places that change at every callback. `cargo bench -p civbb-audio --bench callback`, on an idle PC.

use std::time::Instant;

use civbb_audio::mixer::{SOURCES, Source, Spec, mixer};
use civbb_audio::spatial::Place;
use civbb_audio::{CHANNELS, RATE};

/// What a device takes at once: 10 ms.
const BLOCK: usize = RATE as usize / 100;
/// Callbacks measured.
const COUNT: usize = 2000;

/// Microseconds a callback took with `voices`, sorted.
fn measure(voices: usize, spatial: bool, moving: bool) -> Vec<f64> {
    let (mut control, mut mixer) = mixer();
    let spec = Spec {
        stereo: false,
        normalise: true,
        spatial: f32::from(u8::from(spatial)),
        capacity: BLOCK,
    };
    let mut sources: Vec<Source> = (0..voices)
        .map(|_| control.add(spec, 1.0).expect("room for a source"))
        .collect();
    let noise: Vec<f32> = (0..BLOCK as u32)
        .map(|i| i.wrapping_mul(2_654_435_761) as i32 as f32 / i32::MAX as f32 * 0.1)
        .collect();
    let mut out = [0.0; BLOCK * CHANNELS];
    let mut took: Vec<f64> = (0..COUNT)
        .map(|n| {
            for (i, source) in sources.iter_mut().enumerate() {
                source.push(&noise);
                let turn = i as f32 + if moving { n as f32 * 0.03 } else { 0.0 };
                source.place(Place {
                    towards: [turn.sin(), 0.2, turn.cos()],
                    gain: 0.5,
                });
            }
            let start = Instant::now();
            mixer.render(&mut out);
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    took.sort_by(f64::total_cmp);
    took
}

fn main() {
    println!("microseconds per callback of 10,000 (median / 99 %)");
    for voices in [1, 12, SOURCES] {
        let [mixed, still, moving] = [(false, false), (true, false), (true, true)].map(|(spatial, moving)| {
            let took = measure(voices, spatial, moving);
            format!("{:.0} / {:.0}", took[COUNT / 2], took[COUNT * 99 / 100])
        });
        println!("{voices} voices: mixed only {mixed}, spatial {still}, moving {moving}");
    }
}
