//! Avatars that try to stall or crash who shows them: one with some of everything, changes to it read from bytes, and a
//! run of what a client does with it. Shared by `hostile.rs` and the fuzz target `avatar_run`.

use civbb_anim::ik::Goal;
use civbb_client::cull::MeshBounds;
use civbb_client::frame::Runtime;
use civbb_client::package::Package;
use civbb_core::math::Pose as Origin;
use civbb_format::animator::{
    BlendTree, BlendTreeKind, ChildMotion, Clip, Layer, LayerBlending, LayerGroup, Motion, State, StateMachine,
    Unwritten,
};
use civbb_format::dynamics::{
    Chain, Collider, ContactReceiver, ContactSender, ContactShape, ContactVolume, Graded, ImmobileType, Integration,
    Limit, MultiChild, ReceiverKind, Shape, Version,
};
use civbb_format::hierarchy::Node;
use civbb_format::math::Transform;
use civbb_format::state::{Entry, EntryKind};
use civbb_format::{Caps, Document, validate};
use serde_json::Value;

/// The lean corpus avatar without its own dynamics and contacts. Its meshes keep a few triangles: thousands of numbers would
/// only slow the fuzzer down.
fn lean() -> Document {
    const VERTICES: usize = 24;
    let mut a = civbb_corpus::generate(&civbb_corpus::lean());
    a.dynamics = Default::default();
    a.contacts = Default::default();
    for m in &mut a.meshes {
        m.positions.truncate(VERTICES);
        m.normals.truncate(VERTICES);
        m.tangents.truncate(VERTICES);
        m.uv0.truncate(VERTICES);
        m.uv1.truncate(VERTICES);
        if let Some(s) = &mut m.skin {
            s.vertex_joints.truncate(VERTICES);
            s.vertex_weights.truncate(VERTICES);
        }
        let kept = |t: &&[u32]| t.iter().all(|&i| (i as usize) < VERTICES);
        m.indices = m.indices.chunks(3).filter(kept).flatten().copied().collect();
        m.submeshes.truncate(1);
        m.submeshes[0].index_count = m.indices.len() as u32;
        m.lods.clear();
        for b in &mut m.blend_shapes {
            b.deltas.retain(|d| (d.vertex as usize) < VERTICES);
        }
    }
    a
}

fn volume(node: u32, shape: ContactShape, rotation: [f32; 4]) -> ContactVolume {
    ContactVolume {
        node,
        component: None,
        shape,
        position: [0.0; 3],
        rotation,
    }
}

fn sender(volume: ContactVolume) -> ContactSender {
    ContactSender {
        volume,
        tags: vec!["x".into()],
        local_only: false,
    }
}

fn receiver(volume: ContactVolume, kind: ReceiverKind) -> ContactReceiver {
    ContactReceiver {
        volume,
        tags: vec!["x".into()],
        parameter: None,
        kind,
        allow_self: true,
        allow_others: true,
        local_only: false,
        min_velocity: 0.0,
        face: false,
    }
}

const UNIT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn chain(root: u32) -> Chain {
    let c = Graded::constant;
    Chain {
        root,
        ignore: Vec::new(),
        endpoint: [0.0, 0.1, 0.0],
        multi_child: MultiChild::First,
        version: Version::V1_1,
        integration: Integration::Simplified,
        pull: c(0.2),
        spring: c(0.2),
        stiffness: c(0.0),
        gravity: c(0.5),
        gravity_falloff: c(0.0),
        immobile: c(0.0),
        immobile_type: ImmobileType::AllMotion,
        limit: Limit::None,
        radius: c(0.05),
        colliders: Vec::new(),
        max_stretch: c(0.0),
        max_squish: c(0.0),
        allow_grab: true,
        grab_filter: None,
        allow_posing: true,
        pose_filter: None,
        touch: Default::default(),
        outputs: Default::default(),
    }
}

/// `n` more nodes, each `[0, 0.1, 0]` from the one before; the first of them.
fn tail(a: &mut Document, n: u32) -> u32 {
    let first = a.hierarchy.nodes.len() as u32;
    for i in 0..n {
        a.hierarchy.nodes.push(Node {
            name: format!("tail {i}"),
            parent: Some(if i == 0 { 0 } else { first + i - 1 }),
            rest: Transform {
                translation: [0.0, 0.1, 0.0],
                ..Transform::IDENTITY
            },
            active: true,
        });
    }
    first
}

/// [`lean`] with one more layer: one state with a freeform blend tree of `n` children.
fn tree(n: usize) -> Document {
    let mut a = lean();
    let x = a.state.entries.len() as u32;
    a.state.entries.push(Entry::new("tree x", EntryKind::Float, 0.1));
    a.state.entries.push(Entry::new("tree y", EntryKind::Float, 0.2));
    let clip = a.clips.len() as u32;
    a.clips.push(Clip {
        name: "still".into(),
        length: 1.0,
        ..Clip::default()
    });
    let animator = a.animator.get_or_insert_default();
    let group = animator.groups.len() as u32;
    animator.groups.push(LayerGroup {
        name: "tree".into(),
        weight: 1.0,
        blending: LayerBlending::Override,
    });
    let children = (0..n).map(|i| {
        let angle = i as f32;
        ChildMotion {
            motion: Motion::Clip { clip },
            threshold: 0.0,
            position: [angle.cos() * (1.0 + i as f32), angle.sin() * (1.0 + i as f32)],
            direct_param: None,
            time_scale: 1.0,
            cycle_offset: 0.0,
            mirror: false,
        }
    });
    animator.layers.push(Layer {
        name: "tree".into(),
        group,
        weight: 1.0,
        blending: LayerBlending::Override,
        mask: None,
        state_machine: StateMachine {
            states: vec![State {
                name: "tree".into(),
                motion: Some(Motion::BlendTree(Box::new(BlendTree {
                    kind: BlendTreeKind::FreeformCartesian2D { x, y: x + 1 },
                    children: children.collect(),
                    normalize: false,
                }))),
                speed: 1.0,
                speed_param: None,
                cycle_offset: 0.0,
                cycle_offset_param: None,
                time_param: None,
                unwritten: Unwritten::Rest,
                mirror: false,
                mirror_param: None,
                transitions: Vec::new(),
                actions: Vec::new(),
            }],
            ..StateMachine::default()
        },
    });
    a
}

/// An avatar with some of everything.
pub fn everything() -> Document {
    use civbb_format::constraint::{Constraint, ConstraintKind, ConstraintSource, WorldUp};
    let mut a = tree(5);
    for l in 0..4 {
        let root = tail(&mut a, 4);
        let angle = || Graded {
            value: 40.0,
            curve: vec![[0.0, 0.5], [1.0, 1.0]],
        };
        let rotation = [10.0, 20.0, 30.0];
        a.dynamics.chains.push(Chain {
            limit: match l {
                0 => Limit::None,
                1 => Limit::Angle {
                    max_angle: angle(),
                    rotation,
                },
                2 => Limit::Hinge {
                    max_angle: angle(),
                    rotation,
                },
                _ => Limit::Polar {
                    max_pitch: angle(),
                    max_yaw: angle(),
                    rotation,
                },
            },
            version: if l % 2 == 0 { Version::V1_0 } else { Version::V1_1 },
            integration: if l < 2 {
                Integration::Simplified
            } else {
                Integration::Advanced
            },
            multi_child: MultiChild::Average,
            colliders: vec![0, 1, 2],
            max_stretch: angle(),
            max_squish: angle(),
            ..chain(root)
        });
    }
    let shapes = [
        Shape::Sphere { radius: 0.1 },
        Shape::Capsule {
            radius: 0.1,
            height: 0.4,
        },
        Shape::Plane,
    ];
    for (i, shape) in shapes.into_iter().enumerate() {
        a.dynamics.colliders.push(Collider {
            node: 0,
            shape,
            position: [0.1, 0.1, 0.0],
            rotation: UNIT,
            inside: i == 1,
        });
    }
    for shape in [
        ContactShape::Sphere { radius: 0.4 },
        ContactShape::Capsule {
            radius: 0.2,
            height: 1.0,
        },
        ContactShape::Box { size: [0.5; 3] },
    ] {
        a.contacts.senders.push(sender(volume(1, shape, UNIT)));
        for kind in [ReceiverKind::Constant, ReceiverKind::OnEnter, ReceiverKind::Proximity] {
            a.contacts.receivers.push(receiver(volume(2, shape, UNIT), kind));
        }
    }
    let zero = [0.0; 3];
    let kinds = [
        ConstraintKind::Position { offset: zero },
        ConstraintKind::Rotation { offset: zero },
        ConstraintKind::Scale { offset: [1.0; 3] },
        ConstraintKind::Parent {
            rotation_axes: [true, false, true],
        },
        ConstraintKind::Aim {
            offset: zero,
            aim_axis: [0.0, 0.0, 1.0],
            up_axis: [0.0, 1.0, 0.0],
            world_up: WorldUp::ObjectUp { node: 1 },
        },
        ConstraintKind::LookAt {
            offset: zero,
            roll: 5.0,
            world_up_node: Some(1),
        },
        ConstraintKind::RestRotation,
        ConstraintKind::RestRoll { axis: [1.0, 0.0, 0.0] },
        ConstraintKind::RestAim { axis: [1.0, 0.0, 0.0] },
    ];
    for kind in kinds {
        let target = tail(&mut a, 2);
        a.constraints.push(Constraint {
            kind,
            target,
            sources: [2, 3]
                .map(|node| ConstraintSource {
                    node,
                    weight: 0.7,
                    offset: Transform::IDENTITY,
                })
                .to_vec(),
            weight: 0.8,
            active: true,
            axes: [true; 3],
            rest: Transform::IDENTITY,
            options: Default::default(),
        });
    }
    a
}

/// Numbers that overflow, vanish or turn a sign.
const ODD: [f32; 17] = [
    0.0, -0.0, -1.0, 1.0, 1e-30, -1e-30, 1e-45, 1e4, -1e4, 1e5, 1e6, -1e6, 3e38, -3e38, 1000.0, -1000.0, 0.5,
];
/// Bytes per change.
pub const CHANGE: usize = 8;
/// Changes read from one input at most.
const MOST: usize = 16;

/// [`everything`] as JSON, and where its numbers are, for each part of the document.
pub struct Base {
    json: Value,
    numbers: Vec<Vec<String>>,
}

impl Base {
    pub fn new() -> Self {
        let json = serde_json::to_value(everything()).expect("JSON");
        let parts = json.as_object().expect("a document").iter();
        let numbers = parts.map(|(part, v)| {
            let mut numbers = Vec::new();
            find(v, &mut format!("/{part}"), &mut numbers);
            numbers
        });
        let numbers = numbers.filter(|n| !n.is_empty()).collect();
        Self { json, numbers }
    }

    /// The avatar with the changes in `data`, [`CHANGE`] bytes each: the part, which number (two bytes), how, and
    /// four for its value.
    /// `None` when validation refuses it or it is no avatar.
    pub fn change(&self, data: &[u8]) -> Option<Document> {
        let mut json = self.json.clone();
        for c in data.as_chunks::<CHANGE>().0.iter().take(MOST) {
            let numbers = &self.numbers[usize::from(c[0]) % self.numbers.len()];
            let path = &numbers[usize::from(u16::from_le_bytes([c[1], c[2]])) % numbers.len()];
            let bits = u32::from_le_bytes([c[4], c[5], c[6], c[7]]);
            // An earlier change may have cut it off.
            let Some(number) = json.pointer_mut(path) else { continue };
            match c[3] {
                // Whole numbers stay whole, for indices and counts.
                0..=199 if number.is_u64() => *number = (bits % 300).into(),
                how @ 0..=99 => *number = ODD[usize::from(how) % ODD.len()].into(),
                100..=199 => *number = f32::from_bits(bits).into(),
                // The list the number is in: repeated element by element, or cut.
                how => {
                    let list = path.match_indices('/').rev().find_map(|(at, _)| {
                        let list = json.pointer(&path[..at])?;
                        list.is_array().then_some(at)
                    });
                    let list = list.and_then(|at| json.pointer_mut(&path[..at])?.as_array_mut());
                    let Some(list) = list else { continue };
                    let n = bits as usize % 300;
                    if how < 250 {
                        *list = list.iter().cycle().take(n).cloned().collect();
                    } else {
                        list.truncate(n % 4);
                    }
                }
            }
        }
        let a = serde_json::from_value(json).ok()?;
        validate(&a, &Caps::default(), |_| true).is_ok().then_some(a)
    }
}

/// Pointers to the numbers in `v`, of long lists only to those in the first elements.
fn find(v: &Value, at: &mut String, out: &mut Vec<String>) {
    let n = at.len();
    let mut child = |key: &str, v: &Value| {
        at.push('/');
        at.push_str(key);
        find(v, at, out);
        at.truncate(n);
    };
    match v {
        Value::Array(a) => (a.iter().take(12).enumerate()).for_each(|(i, x)| child(&i.to_string(), x)),
        Value::Object(o) => o.iter().for_each(|(k, x)| child(k, x)),
        Value::Number(_) => out.push(at.clone()),
        _ => {}
    }
}

/// Shows a valid avatar twice, side by side, for some frames, every tracked part reaching for something.
pub fn show(a: Document) {
    for m in &a.materials {
        civbb_render::material::pack(m, &[]);
    }
    for m in &a.meshes {
        MeshBounds::new(m);
    }
    let package = Package::new(a, Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_eyes();
    runtime.extract_to_snapshot();
    let goal = |x, y| {
        Some(Goal {
            pos: [x, y, 0.3],
            rot: UNIT,
        })
    };
    for id in [1, 2] {
        runtime.spawn_package(&package, id, false, Origin::IDENTITY);
    }
    for _ in 0..4 {
        for k in 0..2 {
            let t = &mut runtime.island_mut(k).targets;
            t.head = goal(0.0, 1.5);
            t.hands = [goal(-0.3, 1.2), goal(0.3, 1.2)];
            t.hips = goal(0.0, 0.9);
            t.feet = [goal(-0.1, 0.1), goal(0.1, 0.1)];
        }
        runtime.step(1.0 / 90.0);
    }
}
