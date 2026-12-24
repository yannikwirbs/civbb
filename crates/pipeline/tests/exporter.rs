//! The Unity exporter's output for a generated avatar (#256, `tools/unity-truth/Assets/Editor/ExporterCase.cs`): what
//! Unity shows of it, our runtime shows of the export.

mod common;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use civbb_client::{Island, Model, frame};
use civbb_core::math::{Pose, length, sub};
use civbb_format::Document;
use civbb_format::animator::Target;
use civbb_format::constraint::ConstraintField;
use civbb_format::math::Vec3;
use civbb_pipeline::{Imported, Limits, import, merge, prune};
use common::{same_look, valid};
use serde::Deserialize;

#[derive(Deserialize)]
struct Recording {
    /// Each node's position in Unity's world while the `Body` clip plays.
    world: HashMap<String, Vec3>,
    /// The renderers Unity draws at first, and once the parameter `Show` is on.
    drawn: Vec<String>,
    drawn_with_show: Vec<String>,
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

fn step(island: &mut Island) {
    for _ in 0..3 {
        frame::step(std::slice::from_mut(island), |_, _| true, 1.0 / 60.0);
    }
}

/// The island of `a` after a few frames.
fn shown(a: &Document) -> Island {
    let mut island = Island::new(Arc::new(Model::new(a)), 1, true, Pose::IDENTITY);
    step(&mut island);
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

#[test]
fn renderers_start_and_switch_as_in_unity() {
    let (Imported { mut avatar, .. }, recording) = exported();
    let drawn = |island: &Island| -> Vec<String> {
        let shown = avatar.meshes.iter().zip(island.drawn()).filter(|(_, d)| **d);
        shown.map(|(m, _)| m.name.clone()).collect()
    };
    let mut island = shown(&avatar);
    assert_eq!(drawn(&island), recording.drawn);
    let show = avatar.state.find("Show").expect("the parameter");
    island.set_param(show, 1.0);
    step(&mut island);
    assert_eq!(drawn(&island), recording.drawn_with_show);

    // Merging keeps the hidden ones apart.
    let before = avatar.clone();
    prune(&mut avatar);
    merge(&mut avatar);
    valid(&avatar);
    assert!(avatar.meshes.len() < before.meshes.len());
    same_look(&before, &avatar, "exporter");
}

/// What VRChat's build leaves out is not in the export, and what is off in Unity does nothing (ADR 0198).
#[test]
fn editor_only_objects_and_disabled_constraints_are_left_out() {
    let (Imported { avatar, warnings, .. }, _) = exported();
    let node = |name: &str| avatar.hierarchy.nodes.iter().position(|n| n.name == name);
    assert_eq!((node("Notes"), node("Arrow")), (None, None));
    let constraints: Vec<_> = (avatar.constraints.iter())
        .map(|c| (Some(c.target as usize), c.active))
        .collect();
    assert_eq!(constraints, [(node("Follows"), true), (node("FollowsLater"), false)]);
    let switch = Target::Constraint {
        constraint: 1,
        field: ConstraintField::Active,
    };
    assert!((avatar.clips.iter().flat_map(|c| &c.curves)).any(|c| c.target == switch));
    let lost: Vec<_> = warnings.iter().filter(|w| w.starts_with("not exported")).collect();
    assert_eq!(lost, ["not exported: PositionConstraint (disabled) (1)"]);
}
