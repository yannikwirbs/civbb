//! Audio through the whole compiler (ADR 0162): a package holds only Opus clips, each where its index says, and a clip
//! that cannot be read is silent instead of failing the build.

use std::io::Cursor;

use civbb_format::audio::{AudioClip, AudioSource, ClipFormat, OpusClip, Rolloff, check_clips};
use civbb_format::package::Platform;
use civbb_format::{BlobId, Caps, Package, ReadLimits, SigningKey};
use civbb_pipeline::{Imported, compile};

/// `samples` mono samples of a tone at 48 kHz.
fn tone(samples: u32) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut out = Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(&mut out, spec).unwrap();
    for n in 0..samples {
        w.write_sample((8000.0 * (n as f32 * 0.05).sin()) as i16).unwrap();
    }
    w.finalize().unwrap();
    out.into_inner()
}

#[test]
fn packages_hold_opus_clips() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let mut blobs = std::collections::BTreeMap::new();
    for (name, file) in [("Broken", b"RIFF".to_vec()), ("Tone", tone(4800)), ("Same", tone(4800))] {
        let blob = BlobId::of(&file);
        blobs.insert(blob, file);
        avatar.audio.clips.push(AudioClip {
            name: name.into(),
            format: ClipFormat::Wav,
            blob,
        });
    }
    avatar.audio.sources.push(AudioSource {
        enabled: true,
        node: 0,
        clip: Some(1),
        play_on_active: true,
        looping: false,
        volume: 1.0,
        pitch: 1.0,
        spatial_blend: 1.0,
        min_distance: 1.0,
        max_distance: 10.0,
        rolloff: Rolloff::Logarithmic,
        doppler: 1.0,
    });
    let imported = Imported {
        avatar,
        blobs,
        warnings: Vec::new(),
        numbering: Default::default(),
        scripted: None,
    };
    let key = SigningKey::from_bytes(&[7; 32]);
    let (bytes, report) = compile(imported, Platform::Desktop, &key, None, |_| {}).unwrap();
    let p = Package::decode_verified(&bytes, &key.verifying_key(), &ReadLimits::default()).unwrap();
    let d = p.document(&ReadLimits::default()).unwrap();
    let clip = |id: BlobId| p.blob(id);
    check_clips(&d.audio, &Caps::default(), clip).unwrap();
    let names: Vec<&str> = d.audio.clips.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Broken", "Tone", "Same"]);
    assert_eq!(d.audio.sources[0].clip, Some(1));
    let samples = |i: usize| OpusClip::parse(clip(d.audio.clips[i].blob).unwrap()).unwrap().samples;
    assert_eq!([samples(0), samples(1), samples(2)], [0, 4800, 4800]);
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(
        report.warnings.iter().any(|w| w.contains("\"Broken\" is silent")),
        "{:?}",
        report.warnings
    );
    assert!(p.blobs.values().all(|b| !b.starts_with(b"RIFF")));
}
