//! What the microphone's processing costs per 20 ms on the voice thread (#224, ADR 0187), part by part, while both sides talk
//! and while neither does. `cargo bench -p civbb-audio --bench process`, a few seconds, on an idle PC.

use std::time::Instant;

use civbb_audio::opus::FRAME;
use civbb_audio::process::{Parts, Processor};
#[path = "../tests/made/mod.rs"]
mod made;

/// Microseconds each frame took with `parts`, sorted: what was played is `others`, what is recorded that and `said`.
fn measure(parts: Parts, others: &[f32], said: &[f32]) -> Vec<f64> {
    let mut processor = Processor::new(parts);
    let mut took: Vec<f64> = (others.as_chunks::<FRAME>().0.iter())
        .zip(said.as_chunks::<FRAME>().0)
        .map(|(others, said)| {
            let mut frame: [f32; FRAME] = std::array::from_fn(|i| said[i] + others[i] * 0.3);
            let start = Instant::now();
            processor.played(others);
            processor.process(&mut frame);
            let took = start.elapsed().as_secs_f64() * 1e6;
            std::hint::black_box(frame);
            took
        })
        .collect();
    took.sort_by(f64::total_cmp);
    took
}

fn main() {
    let (others, said) = (made::voice(30, 210.0, 8), made::voice(30, 115.0, 7));
    let silence = vec![0.0; said.len()];
    let none = Parts::NONE;
    println!("microseconds per frame of 20,000 (median / 99 % / most)");
    for (name, parts) in [
        ("echo cancellation", Parts { echo: true, ..none }),
        ("noise suppression", Parts { noise: true, ..none }),
        ("automatic gain", Parts { gain: true, ..none }),
        ("all", Parts::default()),
    ] {
        let [talk, quiet] = [(&others, &said), (&silence, &silence)].map(|(others, said)| {
            let took = measure(parts, others, said);
            let n = took.len();
            format!("{:.0} / {:.0} / {:.0}", took[n / 2], took[n * 99 / 100], took[n - 1])
        });
        println!("{name}: both talk {talk}, silence {quiet}");
    }
}
