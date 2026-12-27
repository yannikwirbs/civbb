//! What dialect 1's animator layers mean in VRChat: the group that adds (ADR 0197) and the mask FX gets (ADR 0262).

use civbb_format::animator::{BodyPart, Layer, Mask, Unwritten};
use civbb_pipeline::gltf_import::{Limits, import};
use serde_json::{Value, json};

use crate::unity_dialect::{fixture, no_files};

/// VRChat adds its Additive playable layer to those below, which the dialect does not say (ADR 0197). Other groups, and
/// one without layers, write no blending, so that a package without an additive controller stays as it was.
#[test]
fn the_group_named_additive_adds() {
    let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
    let groups = &mut doc["extensions"]["X_animator"]["animator"]["groups"];
    groups[1]["name"] = json!("Additive");
    groups
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "Additive", "weight": 1.0}));
    let imported = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
    let groups = serde_json::to_value(imported.avatar.animator.unwrap().groups).unwrap();
    assert_eq!(
        groups,
        json!([
            {"name": "Base", "weight": 1.0},
            {"name": "Additive", "weight": 0.75, "blending": "additive"},
            {"name": "Additive", "weight": 1.0},
        ])
    );
}

/// Without a mask on its first layer FX moves no muscle, whatever its layers' own masks say; objects it still moves. A layer
/// that has nothing to do with muscles gets no mask, which would keep its toggle from being collapsed (ADR 0262).
#[test]
fn fx_without_a_mask_moves_no_muscles() {
    let layers = |first: Value, group: &str| {
        let mut doc: Value = serde_json::from_slice(&fixture("unity-dialect-1.gltf")).unwrap();
        let animator = &mut doc["extensions"]["X_animator"]["animator"];
        animator["groups"][1]["name"] = json!(group);
        let state = &animator["layers"][0]["state_machine"]["states"][0];
        let layer = |name: &str, state_name: &str, motion: Value, on: bool, mask: Value| {
            let mut s = state.clone();
            s["name"] = json!(state_name);
            s["motion"] = motion;
            s["write_defaults"] = json!(on);
            s["transitions"] = json!([]);
            let machine =
                json!({"states": [s], "default_state": 0, "entry_transitions": [], "any_state_transitions": []});
            json!({"name": name, "group": 1, "weight": 1.0, "blending": "Override", "mask": mask, "state_machine": machine})
        };
        let tree = json!({"BlendTree": {"kind": "Direct", "children": [{"motion": {"Clip": 0}, "threshold": 0.0,
            "position": [0.0, 0.0], "direct_param": 1, "time_scale": 1.0, "cycle_offset": 0.0, "mirror": false}], "normalize": false}});
        let own = json!({"body_parts": ["LeftArm"], "transforms": ["Prop"]});
        animator["layers"] = json!([
            layer("None", "(empty)", Value::Null, false, first),
            layer("Toggle", "On", json!({"Clip": 1}), false, Value::Null),
            layer("Muscles", "Pose", json!({"Clip": 0}), true, own),
            layer("Tree", "Pose", tree, true, Value::Null),
            layer("Freezes", "Off", Value::Null, false, Value::Null),
        ]);
        let imported = import(&serde_json::to_vec(&doc).unwrap(), &Limits::default(), no_files).unwrap();
        let prop = imported.avatar.hierarchy.nodes.iter().position(|n| n.name == "Prop");
        (imported.avatar.animator.unwrap().layers, prop.unwrap() as u32)
    };
    let (fx, prop) = layers(Value::Null, "FX");
    // A layer without states, as older exports write it, writes nothing.
    assert_eq!(fx[0].state_machine.states[0].unwritten, Unwritten::Rest);
    assert_eq!(fx[4].state_machine.states[0].unwritten, Unwritten::Hold);
    let none = |transforms| {
        Some(Mask {
            body_parts: vec![],
            transforms,
        })
    };
    let masks: Vec<_> = fx.into_iter().map(|l| l.mask).collect();
    assert_eq!(masks, [None, None, none(Some(vec![prop])), none(None), none(None)]);

    let left = |l: &Layer| l.mask.as_ref().is_some_and(|m| m.body_parts == [BodyPart::LeftArm]);
    let (masked, _) = layers(json!({"body_parts": ["LeftArm"], "transforms": null}), "FX");
    assert!(left(&masked[2]) && masked[3].mask.is_none(), "FX with a mask keeps it");
    let (gesture, _) = layers(Value::Null, "Gesture");
    assert!(
        left(&gesture[2]) && gesture[3].mask.is_none(),
        "only FX has the default"
    );
}
