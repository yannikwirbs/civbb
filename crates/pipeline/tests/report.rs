//! The per-avatar report (ADR 0032): the lean corpus avatar's counts per stage against a golden JSON, the package
//! size against the signed bytes, and the Markdown with and without timings and parity. Set `CIVBB_BLESS=1` to
//! rewrite the golden after an intended change.

use std::path::Path;

use civbb_format::cost::{CpuTimes, GpuTimes, Light, Measured, Parity, Pinned, Rig, RigView, StateParity, ViewScore};
use civbb_format::package::Platform;
use civbb_format::{Package, ReadLimits, SigningKey};
use civbb_pipeline::{Imported, Report, compile};

const KEY: [u8; 32] = [7; 32];

fn lean() -> (Vec<u8>, Report) {
    let imported = Imported {
        avatar: civbb_corpus::generate(&civbb_corpus::lean()),
        blobs: Default::default(),
        warnings: Vec::new(),
        numbering: Default::default(),
        scripted: None,
    };
    compile(imported, Platform::Desktop, &SigningKey::from_bytes(&KEY), None, |_| {}).unwrap()
}

#[test]
fn lean_counts_match_the_golden() {
    let (bytes, report) = lean();
    assert_eq!(report.package_bytes, bytes.len());
    let key = SigningKey::from_bytes(&KEY).verifying_key();
    Package::decode_verified(&bytes, &key, &ReadLimits::default()).unwrap();
    assert_eq!(
        report.stages.iter().map(|s| s.stage).collect::<Vec<_>>(),
        ["source", "prune", "atlas", "merge", "lod", "collapse", "compress"]
    );
    assert!(report.timings.is_none());

    // Counts only: the package size differs by a few bytes between Windows and Linux builds.
    let mut got = serde_json::to_value(&report).unwrap();
    got.as_object_mut().unwrap().remove("package_bytes");
    let json = serde_json::to_string_pretty(&got).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/report-lean.json");
    if std::env::var_os("CIVBB_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &json).unwrap();
    }
    let golden = std::fs::read_to_string(&path).expect("golden missing: run with CIVBB_BLESS=1");
    let want: serde_json::Value = serde_json::from_str(&golden).unwrap();
    assert!(got == want, "report differs from {}:\n{json}", path.display());
}

#[test]
fn markdown_has_a_column_per_stage_and_the_timings() {
    let (_, mut report) = lean();
    let md = report.markdown();
    assert!(
        md.contains("| | source | prune | atlas | merge | lod | collapse | compress | after |"),
        "{md}"
    );
    assert!(md.contains("| LOD 1 triangles |"), "{md}");
    assert!(md.contains("Not measured"), "{md}");

    report.timings = Some(Measured {
        profile: "release".into(),
        cpu: CpuTimes {
            avatars: 100,
            threads: 1,
            ms_per_avatar: 0.0123,
            systems_ms_per_avatar: [("dynamics".to_owned(), 0.01)].into(),
            ..CpuTimes::default()
        },
        gpu: Some(GpuTimes {
            device: "Test GPU".into(),
            gpu_ms_per_avatar: 0.0045,
            ..GpuTimes::default()
        }),
    });
    let md = report.markdown();
    assert!(md.contains("| **per avatar** | **0.0123** |"), "{md}");
    assert!(md.contains("Unpinned"), "{md}");
    let pinned = Pinned {
        logical_cpu: 11,
        efficiency_class: 1,
        ran_on: 11,
    };
    report.timings.as_mut().unwrap().cpu.pinned = Some(pinned);
    let pinned_md = report.markdown();
    assert!(
        pinned_md.contains("Pinned to logical CPU 11 (efficiency class 1, the fastest); ran on CPU 11."),
        "{pinned_md}"
    );
    assert!(md.contains("| per avatar: dynamics | 0.0100 |"), "{md}");
    assert!(md.contains("## GPU (Test GPU)"), "{md}");
    assert!(md.contains("| **GPU per avatar** | **0.0045** |"), "{md}");
    assert!(md.contains("## Parity\n\nNot rendered"), "{md}");

    let view = |name: &str| RigView {
        name: name.into(),
        ..RigView::default()
    };
    let score = |mean, p99| ViewScore {
        mean,
        p99,
        max: p99,
        pixels: 1,
        ..ViewScore::default()
    };
    report.parity = Some(Parity {
        reference: "source".into(),
        rig: Rig {
            width: 640,
            height: 640,
            views: vec![view("front"), view("back")],
            ..Rig::default()
        },
        pixels_per_degree: 67.02,
        states: vec![StateParity {
            name: "Hat=1".into(),
            light: Light::Yellow,
            views: vec![score(0.0123, 0.25), score(0.0, 0.0)],
        }],
        light: Light::Yellow,
        ..Parity::default()
    });
    let md = report.markdown();
    assert!(md.contains("## Parity: yellow"), "{md}");
    assert!(md.contains("| state | front | back | light |"), "{md}");
    assert!(
        md.contains("| Hat=1 | 0.0123 / 0.250 | 0.0000 / 0.000 | yellow |"),
        "{md}"
    );
}
