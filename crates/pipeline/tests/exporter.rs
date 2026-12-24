//! The Unity exporter's output for a generated avatar (#256, `tools/unity-truth/Assets/Editor/ExporterCase.cs`): what
//! Unity shows of it, our runtime shows of the export.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use civbb_client::{Island, Model, frame};
use civbb_core::math::{Pose, length, sub};
use civbb_format::Document;
use civbb_format::math::Vec3;
use civbb_pipeline::{Imported, Limits, import};
use serde::Deserialize;

#[derive(Deserialize)]
struct Recording {
    /// Each node's position in Unity's world while the `Body` clip plays.
    world: HashMap<String, Vec3>,
}

fn read(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/unity").join(name);
    std::fs::read(path).expect("committed")
}

fn exported() -> (Imported, Recording) {
    let imported = import(&read("exporter.glb"), &Limits::default(), |_| None).expect("imports");
    (
        imported,
        serde_json::from_slice(&read("exporter.json")).expect("parses"),
    )
}

/// The island of `a` after a few frames.
fn shown(a: &Document) -> Island {
    let mut island = Island::new(Arc::new(Model::new(a)), 1, true, Pose::IDENTITY);
    for _ in 0..3 {
        frame::step(std::slice::from_mut(&mut island), |_, _| true, 1.0 / 60.0);
    }
    island
}

/// ADR 0198: resizing an avatar by its root is common, and a clip's body pose is in the root's own units.
#[test]
fn an_avatar_resized_by_its_root_has_its_size_and_stands_where_unity_has_it() {
    let (Imported { avatar, .. }, recording) = exported();
    assert_eq!(avatar.hierarchy.nodes[0].rest.scale, [1.5; 3]);
    let island = shown(&avatar);
    assert_eq!(avatar.hierarchy.nodes.len(), recording.world.len());
    for (node, got) in avatar.hierarchy.nodes.iter().zip(island.world()) {
        let [x, y, z] = recording.world[&node.name];
        let off = length(sub(got.pos, [-x, y, z]));
        // The mass model's own error (ADR 0073) times the root's scale.
        assert!(off < 0.003, "{} is {off} m from where Unity has it", node.name);
    }
}
