//! VRChat components read without the SDK (#217, ADR 0258, `tools/unity-truth/Assets/Editor/StandInCase.cs`): a generated
//! package, exported from a project that has only the exporter's stand-ins, and each part's values as the package has them.

use std::path::Path;

use civbb_format::Document;
use civbb_format::animator::{
    Action, BlendTreeKind, BodyPart, EntryOp, Layer, Motion, PartSource, PosePart, PoseSource, Remap,
};
use civbb_format::constraint::{ConstraintKind, ConstraintOptions};
use civbb_format::dynamics::{
    ContactShape, Graded, ImmobileType, Integration, Limit, MultiChild, ReceiverKind, Shape, Touch, Version,
};
use civbb_format::expressions::{Control, ControlKind};
use civbb_format::face::{EyeDriver, Viseme};
use civbb_format::state::{EntryKind, SyncMode};
use civbb_pipeline::{Imported, Limits, import};

const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn exported() -> Imported {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/unity/standin.glb");
    let bytes = std::fs::read(path).expect("committed");
    import(&bytes, &Limits::default(), |_| None).expect("imports")
}

fn node(a: &Document, name: &str) -> u32 {
    let at = a.hierarchy.nodes.iter().position(|n| n.name == name);
    at.expect("the node") as u32
}

fn entry(a: &Document, name: &str) -> u32 {
    a.state.find(name).expect("the entry")
}

#[track_caller]
fn near(got: &[f32], want: &[f32]) {
    let same = got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-3);
    assert!(same, "{got:?} is not {want:?}");
}

#[test]
fn the_descriptor_gives_viewpoint_and_face() {
    let a = exported().avatar;
    let avatar = a.avatar().expect("an avatar");
    near(&avatar.viewpoint, &[-0.01, 1.5, 0.12]);
    let face = avatar.face.as_ref().expect("a face");
    let visemes: Vec<_> = (face.visemes.iter()).map(|v| (v.viseme, v.binds[0].shape)).collect();
    assert_eq!(visemes, [(Viseme::Sil, 1), (Viseme::Aa, 2)]);
    assert_eq!((face.blink.len(), face.blink[0].shape), (1, 0));
    let eyes = face.eyes.as_ref().expect("eyes");
    let bones = EyeDriver::Bones {
        left: Some(node(&a, "LeftEye")),
        right: Some(node(&a, "RightEye")),
    };
    assert_eq!(eyes.driver, bones);
    let ranges = [
        eyes.vertical_up,
        eyes.vertical_down,
        eyes.horizontal_outer,
        eyes.horizontal_inner,
    ];
    near(&ranges.map(|r| r.input_max), &[10.0, 20.0, 30.0, 25.0]);
}

#[test]
fn parameters_are_synced_and_saved_as_the_asset_says() {
    let a = exported().avatar;
    let of = |name| {
        let e = &a.state.entries[entry(&a, name) as usize];
        (e.kind, e.default, e.saved, e.sync)
    };
    assert_eq!(of("Mood"), (EntryKind::Int, 2.0, true, SyncMode::Owner));
    // The file does not say whether this one is synced, as old files don't.
    assert_eq!(of("Wave"), (EntryKind::Float, 0.5, false, SyncMode::Owner));
    assert_eq!(of("Hat"), (EntryKind::Bool, 1.0, true, SyncMode::None));
}

#[test]
fn the_menu_has_every_type_of_control() {
    let a = exported().avatar;
    let menu = &a.avatar().and_then(|v| v.expressions.as_ref()).expect("a menu").menu;
    let [mood, wave, hat, near] = ["Mood", "Wave", "Hat", "Near"].map(|n| Some(entry(&a, n)));
    let all = |c: &Control| (c.name.clone(), c.parameter, c.value, c.sub_parameters.clone());
    let [cheer, toggle, more] = &menu.controls[..] else {
        panic!("{} controls", menu.controls.len());
    };
    assert_eq!(
        (&cheer.kind, all(cheer)),
        (&ControlKind::Button, ("Cheer".into(), mood, 4.0, vec![]))
    );
    assert_eq!(
        (&toggle.kind, all(toggle)),
        (&ControlKind::Toggle, ("Hat".into(), hat, 1.0, vec![]))
    );
    let ControlKind::SubMenu(page) = &more.kind else {
        panic!("{:?}", more.kind);
    };
    let [two, four, dial] = &page.controls[..] else {
        panic!("{} controls", page.controls.len());
    };
    let axes = vec![wave, near];
    assert_eq!(
        (&two.kind, all(two)),
        (&ControlKind::TwoAxisPuppet, ("Two".into(), None, 1.0, axes))
    );
    let axes = vec![wave, near, wave, near];
    assert_eq!(
        (&four.kind, all(four)),
        (&ControlKind::FourAxisPuppet, ("Four".into(), None, 1.0, axes))
    );
    assert_eq!(
        (&dial.kind, all(dial)),
        (&ControlKind::RadialPuppet, ("Dial".into(), hat, 1.0, vec![wave]))
    );
}

#[test]
fn state_behaviours_become_actions() {
    let a = exported().avatar;
    let animator = a.animator.as_ref().expect("an animator");
    let layer = animator.layers.iter().find(|l| l.name == "Base Layer").expect("the layer");
    assert_eq!(animator.groups[layer.group as usize].name, "FX");
    let action = animator
        .groups
        .iter()
        .position(|g| g.name == "Action")
        .expect("the group");
    let [mood, wave, near] = ["Mood", "Wave", "Near"].map(|n| entry(&a, n));
    let part = |part, source| PartSource { part, source };
    let expected = [
        Action::Entries {
            owner_only: true,
            ops: vec![
                EntryOp::Set {
                    param: mood,
                    value: 3.0,
                },
                EntryOp::Add {
                    param: mood,
                    value: -1.0,
                },
                EntryOp::Random {
                    param: wave,
                    min: 0.25,
                    max: 0.75,
                    chance: 0.5,
                },
                EntryOp::Copy {
                    src: wave,
                    dst: near,
                    remap: Some(Remap {
                        from: [0.0, 1.0],
                        to: [-1.0, 2.0],
                    }),
                },
            ],
        },
        Action::PoseSource {
            parts: vec![
                part(PosePart::Head, PoseSource::Animation),
                part(PosePart::LeftHand, PoseSource::Tracking),
                part(PosePart::RightFingers, PoseSource::Animation),
                part(PosePart::Mouth, PoseSource::Tracking),
            ],
        },
        Action::Locomotion { disabled: true },
        Action::LayerWeight {
            layer: 0,
            goal: 0.5,
            duration: 0.25,
        },
        Action::GroupWeight {
            group: action as u32,
            goal: 1.0,
            duration: 0.75,
        },
    ];
    assert_eq!(layer.state_machine.states[0].actions, expected);
}

/// The layer whose states play the SDK's own assets.
fn sdk_layer(a: &Document) -> &Layer {
    let layers = &a.animator.as_ref().expect("an animator").layers;
    layers.iter().find(|l| l.name == "Sdk").expect("the layer")
}

fn motion<'a>(a: &'a Document, state: &str) -> &'a Motion {
    let states = &sdk_layer(a).state_machine.states;
    let state = states.iter().find(|s| s.name == state).expect("the state");
    state.motion.as_ref().expect("a motion")
}

/// The name of a motion's clip, which has no keys.
fn empty_clip<'a>(a: &'a Document, motion: &Motion) -> &'a str {
    let Motion::Clip { clip } = motion else {
        panic!("{motion:?}");
    };
    let clip = &a.clips[*clip as usize];
    assert!(clip.curves.is_empty(), "{}", clip.name);
    &clip.name
}

#[test]
fn sdk_clips_keep_their_names() {
    let a = exported().avatar;
    assert_eq!(empty_clip(&a, motion(&a, "Walk")), "proxy_walk_forward");
    assert_eq!(empty_clip(&a, motion(&a, "Wave")), "proxy_stand_wave");
    let Motion::BlendTree(tree) = motion(&a, "Unknown") else {
        panic!("a tree");
    };
    let names: Vec<_> = tree.children.iter().map(|c| empty_clip(&a, &c.motion)).collect();
    assert_eq!(names, ["(none)", "proxy_walk_forward"]);
}

#[test]
fn an_sdk_blend_tree_becomes_ours() {
    let a = exported().avatar;
    let Motion::BlendTree(tree) = motion(&a, "Prone") else {
        panic!("a tree");
    };
    assert!(matches!(tree.kind, BlendTreeKind::FreeformDirectional2D { .. }), "{:?}", tree.kind);
    let got: Vec<_> = (tree.children.iter())
        .map(|c| (empty_clip(&a, &c.motion), c.position, c.time_scale, c.mirror))
        .collect();
    // The exporter mirrors X in the avatar's space, not in a tree's.
    let [still, forward, right] = ["still", "forward", "right"].map(|n| format!("proxy_low_crawl_{n}"));
    let expected = [
        (&*still, [0.0, 0.0], 1.0, false),
        (&*forward, [0.0, 0.5], 1.0, false),
        (&*forward, [0.0, -0.5], -1.0, false),
        (&*right, [0.5, 0.0], 1.0, false),
        (&*right, [-0.5, 0.0], 1.0, true),
    ];
    assert_eq!(got, expected);
}

#[test]
fn sdk_masks_name_their_fingers() {
    let a = exported().avatar;
    let mask = sdk_layer(&a).mask.as_ref().expect("a mask");
    assert_eq!(mask.body_parts, [BodyPart::LeftFingers]);
}

#[test]
fn a_phys_bone_has_its_values_and_its_collider() {
    let a = exported().avatar;
    let [collider] = &a.dynamics.colliders[..] else {
        panic!("{} colliders", a.dynamics.colliders.len());
    };
    assert_eq!((collider.node, collider.inside), (node(&a, "Hand"), true));
    assert_eq!(
        collider.shape,
        Shape::Capsule {
            radius: 0.06,
            height: 0.3
        }
    );
    near(&collider.position, &[-0.01, 0.02, 0.03]);
    near(&collider.rotation, &[0.0, 0.0, -0.6, 0.8]);

    let tail = &a.dynamics.chains[0];
    assert_eq!(
        (tail.root, &tail.ignore[..]),
        (node(&a, "Tail"), &[node(&a, "TailTip")][..])
    );
    near(&tail.endpoint, &[-0.1, 0.2, -0.3]);
    assert_eq!(tail.multi_child, MultiChild::Average);
    assert_eq!((tail.version, tail.integration), (Version::V1_1, Integration::Advanced));
    assert_eq!(tail.immobile_type, ImmobileType::World);
    let values = [
        &tail.spring,
        &tail.stiffness,
        &tail.gravity,
        &tail.gravity_falloff,
        &tail.immobile,
        &tail.radius,
    ];
    near(&values.map(|g| g.value), &[0.4, 0.1, 0.15, 0.6, 0.7, 0.05]);
    near(
        &[tail.pull.value, tail.max_stretch.value, tail.max_squish.value],
        &[0.3, 0.35, 0.25],
    );
    let curve: Vec<_> = tail.pull.curve.iter().flatten().copied().collect();
    let line: Vec<_> = (0..9).flat_map(|i| [i as f32 / 8.0, 1.0 - i as f32 / 16.0]).collect();
    near(&curve, &line);
    let Limit::Polar {
        max_pitch: Graded { value: pitch, .. },
        max_yaw: Graded { value: yaw, .. },
        rotation,
    } = &tail.limit
    else {
        panic!("{:?}", tail.limit);
    };
    near(&[*pitch, *yaw], &[30.0, 20.0]);
    near(rotation, &[10.0, 0.0, 0.0]);
    assert_eq!(
        (&tail.colliders[..], tail.touch),
        (
            &[0][..],
            Touch {
                own: false,
                others: true
            }
        )
    );
    assert_eq!((tail.allow_grab, tail.allow_posing), (true, false));
}

/// One that starts disabled is there when a clip switches it on, and only then.
#[test]
fn a_clip_switches_a_phys_bone_on() {
    let Imported {
        avatar: a, warnings, ..
    } = exported();
    let roots: Vec<_> = a.dynamics.chains.iter().map(|c| c.root).collect();
    assert_eq!(roots, [node(&a, "Tail"), node(&a, "Ribbon")]);
    let ribbon = &a.dynamics.chains[1];
    assert_eq!((ribbon.version, ribbon.pull.value), (Version::V1_0, 0.8));
    let lost: Vec<_> = (warnings.iter())
        .filter_map(|w| w.strip_prefix("not exported: "))
        .collect();
    for expected in ["VRCPhysBone (disabled) (1)", "disabled start of VRCPhysBone (1)"] {
        assert!(lost.contains(&expected), "{lost:?}");
    }
}

#[test]
fn contacts_have_their_volumes_and_rules() {
    let a = exported().avatar;
    let sender = &a.contacts.senders[0];
    assert_eq!((sender.volume.node, sender.volume.component), (node(&a, "Hand"), None));
    assert_eq!(sender.volume.shape, ContactShape::Sphere { radius: 0.07 });
    near(&sender.volume.position, &[-0.04, 0.0, 0.0]);
    assert_eq!(
        (&sender.tags[..], sender.local_only),
        (&["Hand".into(), "Petting".into()][..], true)
    );

    let [receiver] = &a.contacts.receivers[..] else {
        panic!("{} receivers", a.contacts.receivers.len());
    };
    let volume = &receiver.volume;
    assert_eq!(
        (volume.node, volume.component),
        (node(&a, "Tail"), Some(node(&a, "Hand")))
    );
    assert_eq!(
        volume.shape,
        ContactShape::Capsule {
            radius: 0.2,
            height: 0.9
        }
    );
    near(&volume.position, &[0.0, 0.5, 0.0]);
    assert_eq!(
        (&receiver.tags[..], receiver.local_only),
        (&["Petting".into()][..], false)
    );
    assert_eq!(
        (receiver.parameter, receiver.kind),
        (a.state.find("Near"), ReceiverKind::Proximity)
    );
    assert_eq!((receiver.allow_self, receiver.allow_others), (false, true));
    assert_eq!((receiver.min_velocity, receiver.face), (0.3, false));
}

#[test]
fn a_parent_constraint_has_its_sources_and_offsets() {
    let a = exported().avatar;
    let [c] = &a.constraints[..] else {
        panic!("{} constraints", a.constraints.len());
    };
    assert_eq!(
        c.kind,
        ConstraintKind::Parent {
            rotation_axes: [true; 3]
        }
    );
    assert_eq!(
        (c.target, c.weight, c.active, c.axes),
        (node(&a, "Held"), 0.75, true, [true; 3])
    );
    let options = ConstraintOptions {
        local_space: false,
        freeze: false,
        rebake: false,
    };
    assert_eq!(c.options, options);
    near(&c.rest.translation, &[-0.5, 0.6, 0.7]);
    near(&c.rest.rotation, &[0.0, 0.0, -HALF, HALF]);
    let sources: Vec<_> = c.sources.iter().map(|s| (s.node, s.weight)).collect();
    assert_eq!(sources, [(node(&a, "Hand"), 1.0), (node(&a, "Tail"), 0.5)]);
    near(&c.sources[0].offset.translation, &[-0.1, 0.2, 0.3]);
    near(&c.sources[0].offset.rotation, &[0.0, -HALF, 0.0, HALF]);
}
