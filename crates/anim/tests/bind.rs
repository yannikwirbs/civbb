//! Compile-time binding and clip sampling: slot sharing, defaults, unbound reports, rotation grouping, Euler order,
//! constraint fields (ADR 0040).

use std::f32::consts::{FRAC_PI_2, PI};

use civbb_anim::{Target, bind};
use civbb_core::math::{euler_to_quat, quat_to_euler};
use civbb_format::Document;
use civbb_format::animator::Target as CurveTarget;
use civbb_format::animator::*;
use civbb_format::hierarchy::{Hierarchy, HumanBone, Node};
use civbb_format::math::{Quat, Transform};
use civbb_format::mesh::{BlendShape, Mesh};
use civbb_format::state::{Entry, EntryKind, StateTable};

const ARM_REST: Quat = [0.0, 0.0, 0.382_683_43, 0.923_879_5]; // 45 degrees about Z.

fn node(name: &str, parent: Option<u32>, active: bool) -> Node {
    Node {
        name: name.into(),
        parent,
        rest: Transform::IDENTITY,
        active,
    }
}

/// Body (node 1) carries mesh 0, Arm is node 2, Hat node 3.
const BODY: u32 = 1;
const ARM: u32 = 2;
const HAT: u32 = 3;

fn on(node: u32, property: NodeProperty) -> CurveTarget {
    CurveTarget::Node { node, property }
}

fn mesh(property: MeshProperty) -> CurveTarget {
    CurveTarget::Mesh { mesh: 0, property }
}

fn curve(target: CurveTarget, keys: &[(f32, f32)]) -> Curve {
    // Linear keys.
    let slope = |a: (f32, f32), b: (f32, f32)| (b.1 - a.1) / (b.0 - a.0);
    let keys = (0..keys.len())
        .map(|i| Key {
            time: keys[i].0,
            value: keys[i].1,
            in_tangent: if i > 0 { slope(keys[i - 1], keys[i]) } else { 0.0 },
            out_tangent: if i + 1 < keys.len() {
                slope(keys[i], keys[i + 1])
            } else {
                0.0
            },
        })
        .collect();
    Curve { target, keys }
}

fn clip(curves: Vec<Curve>) -> Clip {
    Clip {
        name: "c".into(),
        length: 1.0,
        looping: false,
        root: None,
        reference_time: 0.0,
        curves,
    }
}

/// Root, `Body` (mesh with `Smile` at rest 0.3), `Body/Arm` (rest 45 degrees about Z), `Hat` (inactive).
fn avatar(clips: Vec<Clip>) -> Document {
    let mut arm = node("Arm", Some(1), true);
    arm.rest.rotation = ARM_REST;
    arm.rest.translation = [0.0, 0.5, 0.0];
    let param = |name: &str, kind| Entry::new(name, kind, 0.25);
    Document {
        hierarchy: Hierarchy {
            nodes: vec![
                node("Root", None, true),
                node("Body", Some(0), true),
                arm,
                node("Hat", Some(0), false),
            ],
        },
        meshes: vec![Mesh {
            name: "Body".into(),
            node: 1,
            blend_shapes: vec![BlendShape {
                name: "Smile".into(),
                default_weight: 0.3,
                deltas: Vec::new(),
            }],
            ..Mesh::default()
        }],
        state: StateTable {
            entries: vec![param("Fl", EntryKind::Float), param("B", EntryKind::Bool)],
        },
        animator: Some(Animator::default()),
        clips,
        ..Document::default()
    }
}

fn close(a: &[f32], b: &[f32]) {
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5), "{a:?} != {b:?}");
}

#[test]
fn binds_targets_with_defaults_and_shares_slots_across_clips() {
    let a = avatar(vec![
        clip(vec![
            curve(
                on(ARM, NodeProperty::Translation { component: 1 }),
                &[(0.0, 1.0), (1.0, 2.0)],
            ),
            curve(mesh(MeshProperty::Weight { shape: 0 }), &[(0.0, 1.0)]),
            curve(on(HAT, NodeProperty::Active), &[(0.0, 1.0)]),
            curve(mesh(MeshProperty::Visible), &[(0.0, 0.0)]),
            curve(CurveTarget::Entry { entry: 0 }, &[(0.0, 0.75)]),
        ]),
        clip(vec![curve(
            on(ARM, NodeProperty::Translation { component: 1 }),
            &[(0.0, 3.0)],
        )]),
    ]);
    let b = bind(&a);
    assert!(b.unbound.is_empty(), "{:?}", b.unbound);
    let t = &b.bindings.targets;
    assert_eq!(
        t,
        &[
            Target::Position(2, 1),
            Target::BlendShape(0, 0),
            Target::Active(3),
            Target::RendererEnabled(0),
            Target::Parameter(0),
        ]
    );
    // Rest pose, blendshape weight (0 to 1), inactive flag, renderer on, parameter default.
    close(&b.bindings.defaults, &[0.5, 0.3, 0.0, 1.0, 0.25]);
    assert_eq!(b.clips[1].curves[0].slot, 0);
    assert_eq!(b.clips[0].slots, [0, 1, 2, 3, 4]);
    assert_eq!(b.clips[1].slots, [0]);

    let mut out = vec![-1.0; b.bindings.len()];
    b.clips[0].sample(0.5, &mut out);
    close(&out, &[1.5, 1.0, 1.0, 0.0, 0.75]);
    // A clip writes only its own slots.
    b.clips[1].sample(0.0, &mut out);
    close(&out, &[3.0, 1.0, 1.0, 0.0, 0.75]);
}

#[test]
fn a_parameter_slot_defaults_to_the_entry_rest() {
    // Lowered Unity content: the entry starts at the expression default, Write Defaults restores the animator's (#115).
    let mut a = avatar(vec![clip(vec![curve(CurveTarget::Entry { entry: 0 }, &[(0.0, 0.75)])])]);
    a.state.entries[0].rest = Some(0.5);
    close(&bind(&a).bindings.defaults, &[0.5]);
}

#[test]
fn reports_what_does_not_bind() {
    let cases = [
        (
            curve(CurveTarget::Entry { entry: 1 }, &[(0.0, 1.0)]),
            "only float parameters can be animated",
        ),
        (curve(on(BODY, NodeProperty::Active), &[]), "no keys"),
        (
            curve(
                CurveTarget::Humanoid {
                    property: HumanoidProperty::Muscle {
                        bone: HumanBone::Jaw,
                        axis: 2,
                    },
                },
                &[(0.0, 1.0)],
            ),
            "no muscle frames (#53)",
        ),
        (
            curve(
                CurveTarget::Humanoid {
                    property: HumanoidProperty::Body { component: 0 },
                },
                &[(0.0, 1.0)],
            ),
            "no humanoid with hips, upper arms and upper legs",
        ),
        (
            curve(
                mesh(MeshProperty::Material {
                    field: civbb_format::material::MaterialField::ShadeColor,
                    component: 0,
                    srgb: true,
                }),
                &[(0.0, 1.0)],
            ),
            "no material on the renderer has the field",
        ),
    ];
    for (c, reason) in cases {
        let b = bind(&avatar(vec![clip(vec![c.clone()])]));
        assert_eq!(b.unbound.len(), 1, "{c:?}");
        assert_eq!(
            (b.unbound[0].clip, b.unbound[0].curve, b.unbound[0].reason),
            (0, 0, reason)
        );
        assert!(b.bindings.is_empty() && b.clips[0].slots.is_empty());
    }
}

#[test]
fn material_slots_bind_with_the_submesh_material_as_default_and_reject_other_indices() {
    use civbb_format::material::{AlphaMode, Material, MaterialModel, Unlit};
    use civbb_format::mesh::Submesh;
    let with = |c: Curve| {
        let mut a = avatar(vec![clip(vec![c])]);
        let unlit = Material {
            name: "m".into(),
            model: MaterialModel::Unlit(Unlit {
                color: [1.0; 4],
                color_tex: None,
            }),
            alpha: AlphaMode::Opaque,
            double_sided: false,
            order: 0,
        };
        a.materials = vec![unlit; 3];
        a.meshes[0].submeshes = [0, 1]
            .map(|material| Submesh {
                first_index: 0,
                index_count: 0,
                material,
            })
            .to_vec();
        bind(&a)
    };
    let b = with(curve(mesh(MeshProperty::MaterialSlot { submesh: 1 }), &[(0.0, 2.0)]));
    assert!(b.unbound.is_empty(), "{:?}", b.unbound);
    assert_eq!(b.bindings.targets, [Target::MaterialSlot(0, 1)]);
    assert_eq!(b.bindings.defaults, [1.0], "the submesh's own material");
    for (c, reason) in [
        (
            curve(mesh(MeshProperty::MaterialSlot { submesh: 2 }), &[(0.0, 0.0)]),
            "no such material slot",
        ),
        (
            curve(mesh(MeshProperty::MaterialSlot { submesh: 0 }), &[(0.0, 3.0)]),
            "material slot key is not a material index",
        ),
        (
            curve(mesh(MeshProperty::MaterialSlot { submesh: 0 }), &[(0.0, 0.5)]),
            "material slot key is not a material index",
        ),
    ] {
        let b = with(c);
        assert_eq!(b.unbound.iter().map(|u| u.reason).collect::<Vec<_>>(), [reason]);
    }
}

#[test]
fn duplicate_bindings_keep_the_first_curve() {
    let a = avatar(vec![clip(vec![
        curve(on(HAT, NodeProperty::Active), &[(0.0, 1.0)]),
        curve(on(HAT, NodeProperty::Active), &[(0.0, 0.0)]),
        curve(on(ARM, NodeProperty::Rotation { component: 3 }), &[(0.0, 1.0)]),
        curve(on(ARM, NodeProperty::Rotation { component: 3 }), &[(0.0, 0.0)]),
    ])]);
    let b = bind(&a);
    let reasons: Vec<_> = b.unbound.iter().map(|u| (u.curve, u.reason)).collect();
    assert_eq!(reasons, [(1, "duplicate binding"), (3, "duplicate binding")]);
    let mut out = vec![0.0; b.bindings.len()];
    b.clips[0].sample(0.0, &mut out);
    assert_eq!(out[0], 1.0);
}

#[test]
fn partial_quaternion_curves_fill_from_rest_and_normalise() {
    // Only w is animated, from 1 to 0: x, y, z hold the rest rotation; the result is renormalised.
    let a = avatar(vec![clip(vec![curve(
        on(ARM, NodeProperty::Rotation { component: 3 }),
        &[(0.0, 0.0), (1.0, 2.0)],
    )])]);
    let b = bind(&a);
    assert_eq!(
        b.bindings.targets,
        (0..4).map(|i| Target::Rotation(2, i)).collect::<Vec<_>>()
    );
    close(&b.bindings.defaults, &ARM_REST);
    assert_eq!(b.clips[0].slots, [0, 1, 2, 3]);
    let mut out = vec![0.0; 4];
    b.clips[0].sample(0.0, &mut out);
    close(&out, &[0.0, 0.0, 1.0, 0.0]);
    b.clips[0].sample(1.0, &mut out);
    let z = ARM_REST[2];
    let len = (z * z + 4.0f32).sqrt();
    close(&out, &[0.0, 0.0, z / len, 2.0 / len]);
}

#[test]
fn euler_curves_write_the_quaternion_slots() {
    let a = avatar(vec![
        clip(vec![curve(on(ARM, euler(1)), &[(0.0, 0.0), (1.0, PI)])]),
        clip(vec![curve(
            on(ARM, NodeProperty::Rotation { component: 0 }),
            &[(0.0, 0.0)],
        )]),
    ]);
    let b = bind(&a);
    assert!(b.unbound.is_empty());
    // Both clips share the node's quaternion slots.
    assert_eq!(b.bindings.len(), 4);
    assert_eq!(b.clips[0].slots, [0, 1, 2, 3]);
    let mut out = vec![0.0; 4];
    // Rest is 45 degrees about Z: x and z hold their rest angles, y is animated to 90 degrees at t = 0.5.
    b.clips[0].sample(0.5, &mut out);
    close(&out, &euler_to_quat([0.0, 90.0, 45.0]));
}

fn euler(axis: u8) -> NodeProperty {
    NodeProperty::EulerRotation {
        axis,
        order: EulerOrder::Zxy,
    }
}

#[test]
fn quaternion_curves_win_over_euler_curves_on_one_node() {
    let a = avatar(vec![clip(vec![
        curve(on(ARM, euler(0)), &[(0.0, FRAC_PI_2)]),
        curve(on(ARM, NodeProperty::Rotation { component: 3 }), &[(0.0, 1.0)]),
    ])]);
    let b = bind(&a);
    let reasons: Vec<_> = b.unbound.iter().map(|u| (u.curve, u.reason)).collect();
    assert_eq!(reasons, [(0, "Euler curve on a node with quaternion curves")]);
    assert!(b.clips[0].eulers.is_empty());
}

fn mul(a: Quat, b: Quat) -> Quat {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn axis(i: usize, deg: f32) -> Quat {
    let (s, c) = (deg.to_radians() / 2.0).sin_cos();
    let mut q = [0.0, 0.0, 0.0, c];
    q[i] = s;
    q
}

#[test]
fn euler_order_is_z_then_x_then_y() {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    close(&euler_to_quat([0.0, 90.0, 0.0]), &[0.0, h, 0.0, h]);
    for e in [[30.0, 40.0, 50.0], [-80.0, 170.0, -10.0], [10.0, -120.0, 95.0]] {
        let expected = mul(mul(axis(1, e[1]), axis(0, e[0])), axis(2, e[2]));
        close(&euler_to_quat(e), &expected);
        let back = quat_to_euler(expected);
        assert!(
            back.iter().zip(e).all(|(a, b)| (a - b).abs() < 1e-3),
            "{back:?} != {e:?}"
        );
    }
    // Gimbal lock at x = 90: Y and Z coincide; the round trip keeps the rotation, not the angles.
    let q = euler_to_quat([90.0, 20.0, 30.0]);
    let back = euler_to_quat(quat_to_euler(q));
    let dot: f32 = q.iter().zip(back).map(|(a, b)| a * b).sum();
    assert!(dot.abs() > 1.0 - 1e-5, "{q:?} vs {back:?}");
}

#[test]
fn corpus_avatars_bind_completely() {
    for spec in [civbb_corpus::lean(), civbb_corpus::bloated()] {
        let a = civbb_corpus::generate(&spec);
        let b = bind(&a);
        assert!(
            b.unbound.is_empty(),
            "{}: {:?}",
            spec.name,
            &b.unbound[..b.unbound.len().min(5)]
        );
        assert_eq!(b.clips.len(), a.clips.len());
        let mut out = b.bindings.defaults.clone();
        for c in &b.clips {
            c.sample(0.0, &mut out);
        }
    }
}

#[test]
fn constraint_fields_bind_with_the_stored_values_as_defaults() {
    use civbb_format::constraint::{Constraint, ConstraintField as F, ConstraintKind, ConstraintSource};
    let constraint = |kind, weight| Constraint {
        kind,
        target: 2,
        sources: vec![ConstraintSource {
            node: 3,
            weight: 0.6,
            offset: Transform::IDENTITY,
        }],
        weight,
        active: true,
        axes: [true; 3],
        rest: Transform::IDENTITY,
        options: Default::default(),
    };
    let field = |field| CurveTarget::Constraint { constraint: 1, field };
    let mut a = avatar(vec![clip(vec![
        curve(field(F::Weight), &[(0.0, 0.0)]),
        curve(field(F::Active), &[(0.0, 0.0)]),
        curve(field(F::SourceWeight { source: 0 }), &[(0.0, 0.0)]),
        curve(field(F::Freeze), &[(0.0, 1.0)]),
        curve(field(F::SourceWeight { source: 1 }), &[(0.0, 0.0)]),
    ])]);
    a.constraints = vec![
        constraint(ConstraintKind::Position { offset: [0.0; 3] }, 0.1),
        constraint(ConstraintKind::Rotation { offset: [0.0; 3] }, 0.9),
        constraint(ConstraintKind::Rotation { offset: [0.0; 3] }, 0.2),
    ];
    let b = bind(&a);
    assert_eq!(
        b.bindings.targets,
        [
            Target::Constraint(1, F::Weight),
            Target::Constraint(1, F::Active),
            Target::Constraint(1, F::SourceWeight { source: 0 }),
            Target::Constraint(1, F::Freeze),
        ]
    );
    // The stored values are the defaults.
    close(&b.bindings.defaults, &[0.9, 1.0, 0.6, 0.0]);
    let reasons: Vec<_> = b.unbound.iter().map(|u| (u.curve, u.reason)).collect();
    assert_eq!(reasons, [(4, "no such constraint source")]);
}
