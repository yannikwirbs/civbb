//! The Unity exporter's output for a generated avatar (#256, `tools/unity-truth/Assets/Editor/ExporterCase.cs`): what
//! Unity shows of it, our runtime shows of the export.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::common::{same_look, valid};
use civbb_client::{Island, Model, frame};
use civbb_core::math::{Pose, length, sub};
use civbb_format::Document;
use civbb_format::animator::{BodyPart, Target};
use civbb_format::constraint::ConstraintField;
use civbb_format::math::Vec3;
use civbb_pipeline::{Imported, Limits, import, merge, prune};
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
    let (Imported { avatar, .. }, _) = exported();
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
}

/// The compile report repeats these: nothing that Unity shows is missing without a word.
#[test]
fn what_is_left_out_is_listed() {
    let (Imported { warnings, .. }, _) = exported();
    let lost: Vec<_> = (warnings.iter())
        .filter_map(|w| w.strip_prefix("not exported: "))
        .collect();
    let expected = [
        "Cycle Offset setting of a clip (1)",
        "Mirror setting of a clip (1)",
        // A sub-state machine's behaviour counts for each of its two states.
        "Noted (2)",
        "PositionConstraint (disabled) (1)",
        "additive reference pose from another clip (1)",
        "blendshape frames before the last (1)",
        "constraint source outside the avatar (1)",
        "material beyond the mesh's submeshes (1)",
        "object reference curve (2)",
        "parameter with two types (1)",
        "submesh without triangles or a material (1)",
        "synced animator layer (1)",
        "transition without a target or parameter (1)",
        "way through sub-state machines that leads back to itself (1)",
    ];
    assert_eq!(lost, expected);
}

/// The frame an additive layer measures from (ADR 0205); most clips say nothing, which is the first.
#[test]
fn a_clip_keeps_the_time_of_its_reference_pose() {
    let (Imported { avatar, .. }, _) = exported();
    let times: Vec<_> = avatar
        .clips
        .iter()
        .map(|c| (c.name.as_str(), c.reference_time))
        .collect();
    assert_eq!(
        times,
        [
            ("Body", 0.0),
            ("Nothing", 0.0),
            ("Show", 0.0),
            ("Body", 0.25),
            ("From another", 0.0)
        ]
    );
}

/// Unity lets a controller's only layer write the body pose past its mask, but VRChat masks all of Gesture with that one.
/// FX has no mask here and gets VRChat's (ADR 0262).
#[test]
fn the_mask_of_an_only_layer_passes_the_body_pose() {
    let (Imported { avatar, .. }, _) = exported();
    let animator = avatar.animator.expect("an animator");
    let masks: Vec<_> = (animator.layers.iter())
        .filter_map(|l| {
            let group = animator.groups[l.group as usize].name.as_str();
            Some((group, l.mask.as_ref()?.body_parts.as_slice()))
        })
        .collect();
    use BodyPart::{LeftLeg, Root};
    assert_eq!(
        masks,
        [
            ("FX", &[][..]),
            ("Other", &[LeftLeg]),
            ("Action", &[Root, LeftLeg]),
            ("Gesture", &[LeftLeg])
        ]
    );
}

/// A submesh left out moves those after it up; the clip that swaps a material of theirs still finds it.
#[test]
fn material_swaps_find_their_submesh_after_one_left_out() {
    let (Imported { avatar, .. }, _) = exported();
    let material = |name: &str| avatar.materials.iter().position(|m| m.name == name).expect("exported") as u32;
    let slots = avatar.meshes.iter().position(|m| m.name == "Slots").expect("exported");
    let mesh = &avatar.meshes[slots];
    let own: Vec<_> = mesh.submeshes.iter().map(|s| s.material).collect();
    assert_eq!(own, [material("First"), material("Second")]);
    let mut island = shown(&avatar);
    island.set_param(avatar.state.find("Show").expect("the parameter"), 1.0);
    step(&mut island);
    let mut now = Vec::new();
    island.submesh_materials(&avatar, slots as u32, &mut now);
    assert_eq!(now, [material("First"), material("Swapped")]);
}
