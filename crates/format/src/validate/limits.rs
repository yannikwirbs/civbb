//! Tests of the caps on lists and the ranges of numbers (ADR 0179): one avatar per rule, each refused where it breaks it.

use super::*;
use crate::animator::{BlendTree, BlendTreeKind, ChildMotion, Condition, ConditionMode, Mask, Motion};
use crate::dynamics::{Collider, ContactShape, Dynamics, Graded, Limit, Shape, Shared, Touch};
use crate::face::ShapeBind;
use crate::testutil::sample_avatar;

/// Applies `change` to a valid avatar, which must then fail with `problem` at `path` and nowhere else.
fn refused(path: &str, problem: &str, change: impl FnOnce(&mut Document)) {
    let mut a = sample_avatar();
    change(&mut a);
    let errors = validate(&a, &Caps::default(), |_| true).expect_err(path);
    let expected = |e: &ValidationError| e.path.contains(path) && e.problem.contains(problem);
    assert!(
        errors.iter().all(expected),
        "not only {problem:?} at {path}: {errors:?}"
    );
}

#[test]
fn rotations_are_unit_quaternions() {
    const LONG: Quat = [2.0, 2.0, 2.0, 0.0];
    let problem = "not a unit quaternion";
    refused("hierarchy.nodes[1]", problem, |a| {
        a.hierarchy.nodes[1].rest.rotation = LONG
    });
    refused("contacts[0]", problem, |a| {
        a.contacts.receivers[0].volume.rotation = LONG
    });
    refused("contacts[0]", problem, |a| {
        a.contacts.receivers[0].volume.rotation = [0.0; 4]
    });
    refused("colliders[0]", problem, |a| a.dynamics.colliders[0].rotation = LONG);
    refused("constraints[0]", problem, |a| a.constraints[0].rest.rotation = LONG);
    refused("constraints[0]", problem, |a| {
        a.constraints[0].sources[0].offset.rotation = LONG
    });
}

#[test]
fn numbers_stay_in_range() {
    let problem = "non-finite number or one beyond";
    refused("nodes[1]", problem, |a| a.hierarchy.nodes[1].rest.translation[0] = 1e20);
    refused("nodes[1]", problem, |a| a.hierarchy.nodes[1].rest.scale[2] = -1e20);
    refused("colliders[0]", problem, |a| a.dynamics.colliders[0].position[1] = 1e20);
    refused("colliders[0]", problem, |a| {
        a.dynamics.colliders[0].shape = Shape::Sphere { radius: 1e20 }
    });
    refused("contacts[0]", problem, |a| {
        a.contacts.receivers[0].volume.shape = ContactShape::Box { size: [1e20; 3] }
    });
    refused("chains[0]", problem, |a| a.dynamics.chains[0].endpoint[0] = 1e20);
    // 0 times a curve that overflows between two finite points.
    refused("chains[0]", problem, |a| {
        a.dynamics.chains[0].limit = Limit::Hinge {
            max_angle: Graded {
                value: 0.0,
                curve: vec![[0.0, -3e38], [1.0, 3e38]],
            },
            rotation: [0.0; 3],
        }
    });
    refused("constraints[0]", problem, |a| a.constraints[0].weight = 1e20);
    // Mirrored, flattened and large ones are ordinary.
    let mut a = sample_avatar();
    a.hierarchy.nodes[1].rest.scale = [-100.0, 0.0, 1.0];
    validate(&a, &Caps::default(), |_| true).expect("valid");
}

#[test]
fn lists_are_capped() {
    let caps = Caps::default();
    let problem = "exceeds cap";
    refused("ignored by chains", problem, |a| {
        a.dynamics.chains[0].ignore = vec![0; caps.chain_ignored + 1]
    });
    refused("chains[0]", "named twice", |a| {
        a.dynamics.chains[0].colliders = vec![0; 2]
    });
    refused("colliders of chains", problem, |a| {
        // Every chain names all of them, each once.
        a.dynamics.colliders = vec![a.dynamics.colliders[0].clone(); caps.colliders];
        a.dynamics.chains[0].colliders = (0..caps.colliders as u32).collect();
        a.dynamics.chains = vec![a.dynamics.chains[0].clone(); caps.chain_colliders / caps.colliders + 1];
    });
    refused("constraint sources", problem, |a| {
        a.constraints[0].sources = vec![a.constraints[0].sources[0].clone(); caps.constraint_sources + 1]
    });
    refused("face.binds", problem, |a| {
        let face = a.avatar_mut().and_then(|r| r.face.as_mut()).expect("the sample's");
        let bind = ShapeBind {
            mesh: 0,
            shape: 0,
            weight: 1.0,
        };
        face.visemes[0].binds = vec![bind; caps.face_binds + 1];
    });
    refused("joints", problem, |a| {
        let skin = a.meshes[0].skin.as_mut().expect("the sample's");
        skin.joints = vec![0; caps.joints + 1];
        skin.inverse_bind = vec![skin.inverse_bind[0]; caps.joints + 1];
    });
    refused("submeshes", problem, |a| {
        let empty = Submesh {
            index_count: 0,
            ..a.meshes[0].submeshes[0]
        };
        a.meshes[0].submeshes.resize(caps.submeshes + 1, empty);
    });
    // Each range is fine, but together they draw the triangles twice.
    refused("meshes[0].submeshes", "more indices than the mesh's", |a| {
        let s = a.meshes[0].submeshes[0];
        a.meshes[0].submeshes.push(s);
    });
}

#[test]
fn lists_of_the_animator_are_capped() {
    let caps = Caps::default();
    let tree = |kind, n| {
        let child = ChildMotion {
            motion: Motion::Clip { clip: 0 },
            threshold: 0.0,
            position: [0.0; 2],
            direct_param: None,
            time_scale: 1.0,
            cycle_offset: 0.0,
            mirror: false,
        };
        let tree = BlendTree {
            kind,
            children: vec![child; n],
            normalize: false,
        };
        move |a: &mut Document| {
            let machine = &mut a.animator.as_mut().expect("the sample's").layers[0].state_machine;
            machine.states[0].motion = Some(Motion::BlendTree(Box::new(tree)));
        }
    };
    let freeform = BlendTreeKind::FreeformCartesian2D { x: 0, y: 0 };
    let mut a = sample_avatar();
    tree(freeform, caps.freeform_children)(&mut a);
    validate(&a, &caps, |_| true).expect("as many as allowed");
    refused(
        "layers[0].states[0]",
        "freeform blend tree with more",
        tree(freeform, caps.freeform_children + 1),
    );
    refused(
        "blend tree children",
        "exceeds cap",
        tree(BlendTreeKind::Direct, caps.blend_tree_children + 1),
    );
    refused("curves of the clips states play", "exceeds cap", |a| {
        // One long clip, played by every child of a tree.
        let curve = a.clips[0].curves[0].clone();
        a.clips[0].curves = vec![curve; caps.played_curves / 1000 + 1];
        tree(BlendTreeKind::Direct, 1000)(a);
    });
    refused("transition conditions", "exceeds cap", |a| {
        let machine = &mut a.animator.as_mut().expect("the sample's").layers[0].state_machine;
        let condition = Condition {
            param: 0,
            mode: ConditionMode::If,
            threshold: 0.0,
        };
        machine.states[0].transitions[0].conditions = vec![condition; caps.conditions + 1];
    });
    refused("animator actions", "exceeds cap", |a| {
        let machine = &mut a.animator.as_mut().expect("the sample's").layers[0].state_machine;
        let off = crate::animator::Action::Locomotion { disabled: true };
        machine.states[0].actions = vec![off; caps.actions + 1];
    });
    refused("mask nodes", "exceeds cap", |a| {
        a.animator.as_mut().expect("the sample's").layers[0].mask = Some(Mask {
            transforms: Some(vec![0; caps.mask_nodes + 1]),
            ..Mask::default()
        })
    });
}

/// Refused before the loops, which look each frame's bone up in the list of bones: no error about a single bone.
#[test]
fn many_bones_and_muscle_frames_are_refused_at_once() {
    refused("humanoid", "bones or muscle frames", |a| {
        let h = a.avatar_mut().and_then(|r| r.humanoid.as_mut()).expect("the sample's");
        h.bones = vec![h.bones[0]; 50_000];
        h.muscle_frames = vec![h.muscle_frames[0].clone(); 50_000];
    });
}

#[test]
fn hands_are_capped_spheres_and_capsules_and_add_no_bytes_when_absent() {
    let a = sample_avatar();
    let json = serde_json::to_string(&a.dynamics).expect("serialises");
    assert!(!json.contains("global") && !json.contains("touch"), "{json}");

    let mut a = sample_avatar();
    let hand = Collider {
        shape: Shape::Sphere { radius: 0.05 },
        inside: false,
        ..a.dynamics.colliders[0].clone()
    };
    a.dynamics.global = vec![hand.clone(); Caps::default().global_colliders];
    a.dynamics.chains[0].touch = Touch {
        own: true,
        others: false,
    };
    validate(&a, &Caps::default(), |_| true).expect("sixteen hands");
    let back: Dynamics = serde_json::from_str(&serde_json::to_string(&a.dynamics).expect("serialises")).expect("reads");
    assert_eq!(back, a.dynamics);

    let many = vec![hand.clone(); Caps::default().global_colliders + 1];
    refused("dynamics.global", "exceeds cap", |a| a.dynamics.global = many);
    let one = |change: fn(&mut Collider)| {
        let mut c = hand.clone();
        change(&mut c);
        move |a: &mut Document| a.dynamics.global = vec![c]
    };
    refused("global[0]", "out of range", one(|c| c.node = 40));
    refused("global[0]", "", one(|c| c.position[0] = f32::NAN));
    refused("global[0]", "not a sphere or capsule", one(|c| c.shape = Shape::Plane));
    refused("global[0]", "not a sphere or capsule", one(|c| c.inside = true));
}

#[test]
fn authors_global_colliders_are_capped_spheres_and_capsules_and_add_no_bytes_when_absent() {
    let mut a = sample_avatar();
    let json = serde_json::to_string(&a.dynamics).expect("serialises");
    assert!(!json.contains("shared"), "{json}");

    a.dynamics.colliders[0].shape = Shape::Sphere { radius: 0.05 };
    a.dynamics.colliders[0].inside = false;
    let shared = Shared {
        collider: 0,
        touch: Touch {
            own: true,
            others: false,
        },
    };
    a.dynamics.shared = vec![shared; Caps::default().shared_colliders];
    assert_eq!(a.dynamics.shared.len(), 4);
    validate(&a, &Caps::default(), |_| true).expect("four");
    let back: Dynamics = serde_json::from_str(&serde_json::to_string(&a.dynamics).expect("serialises")).expect("reads");
    assert_eq!(back, a.dynamics);

    refused("dynamics.shared", "exceeds cap", |a| {
        a.dynamics.shared = vec![Shared::default(); 5]
    });
    refused("shared[0]", "out of range", |a| {
        a.dynamics.shared = vec![Shared {
            collider: 40,
            ..Shared::default()
        }]
    });
    let one = |change: fn(&mut Collider)| {
        move |a: &mut Document| {
            a.dynamics.colliders[0].shape = Shape::Sphere { radius: 0.05 };
            a.dynamics.colliders[0].inside = false;
            change(&mut a.dynamics.colliders[0]);
            a.dynamics.shared = vec![Shared::default()];
        }
    };
    refused("shared[0]", "not a sphere or capsule", one(|c| c.shape = Shape::Plane));
    refused("shared[0]", "not a sphere or capsule", one(|c| c.inside = true));
}
