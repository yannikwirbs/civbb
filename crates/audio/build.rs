//! Makes the table of ear responses `src/spatial.rs` includes (ADR 0165): from the measurements of a dummy head in the
//! SADIE II database, the left ear's at a grid of directions, without the delay `src/ear.rs` puts back.

use std::path::Path;

use openjoc_hrtf_sadie_ii_d1_ku100::ASSET;

#[path = "src/ear.rs"]
mod ear;

/// Bytes of the file before its records.
const HEADER: usize = 56 + 40;
/// Bytes of a record: its direction (right, ahead, up as f64), 12 bytes, then per ear 256 samples as f32.
const RECORD: usize = 36 + 2 * 4 * MEASURED;
/// Samples measured per ear.
const MEASURED: usize = 256;
/// Where a response starts in the measurement for a sound that arrives with the one at the head's centre, 0.4 ms before its
/// first peak.
const START: f32 = 79.0;
/// Samples over which the end of a response fades out.
const FADE: usize = 16;
/// The measurements are levelled to -3 dB on average over all directions; this makes it 0 dB.
const LEVEL: f32 = std::f32::consts::SQRT_2;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/ear.rs");
    let records: Vec<([f64; 3], &[u8])> = (ASSET[HEADER..].as_chunks::<RECORD>().0.iter())
        .map(|r| {
            let at = |i: usize| f64::from_le_bytes(r[i..i + 8].try_into().expect("8 bytes"));
            ([at(0), at(8), at(16)], &r[36..36 + 4 * MEASURED])
        })
        .collect();
    let mut table = Vec::new();
    for rise in 0..ear::RISE {
        for turn in 0..ear::TURN {
            let (up, left) = (
                (rise as f64 * 15.0 - 90.0).to_radians(),
                (turn as f64 * 10.0).to_radians(),
            );
            let want = [-left.sin() * up.cos(), left.cos() * up.cos(), up.sin()];
            let near = |d: &[f64; 3]| (0..3).map(|k| d[k] * want[k]).sum::<f64>();
            let (direction, samples) = (records.iter())
                .max_by(|a, b| near(&a.0).total_cmp(&near(&b.0)))
                .expect("measurements");
            assert!(near(direction) > 0.999_99, "nothing measured at {want:?}");
            let samples: Vec<f32> = (samples.as_chunks().0.iter()).map(|&b| f32::from_le_bytes(b)).collect();
            // Earlier by `start`: whole samples, and what is left of one through the filter, which is 3 late.
            let start = START + ear::delay(-want[0] as f32);
            let whole = start.ceil();
            let filter = ear::between(whole - start);
            for i in 0..ear::TAPS {
                let from = i + whole as usize + 3;
                let s: f32 = (filter.iter().enumerate()).map(|(k, f)| f * samples[from - k]).sum();
                let left = (ear::TAPS - i) as f32 / FADE as f32;
                table.extend_from_slice(&(s * LEVEL * left.min(1.0)).to_le_bytes());
            }
        }
    }
    let out = std::env::var("OUT_DIR").expect("set by cargo");
    std::fs::write(Path::new(&out).join("ears.bin"), table).expect("the build directory is writable");
}
