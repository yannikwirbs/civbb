//! Contact conformance, hand-derived from ADR 0017: receiver types, tags, self and others, permits, local-only,
//! capsules, scale and clamps, inactive nodes, OnEnter speed, and the grid against brute force (`tests/vrc_contact.rs`
//! has the SDK recordings).

use civbb_core::math::{
    IDENTITY, Pose, add, euler_to_quat, length, rotate, scale, sub, transform_point, world_matrices, world_poses,
};
use civbb_dynamics::contact::{Participant, segment_distance, step};
use civbb_dynamics::{ContactRig, ContactState, Drawn};
use civbb_format::Document;
use civbb_format::dynamics::*;
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::math::{Transform, Vec3};

fn sphere(radius: f32) -> ContactShape {
    ContactShape::Sphere { radius }
}

fn vol(shape: ContactShape) -> ContactVolume {
    ContactVolume {
        node: 0,
        component: None,
        shape,
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
    }
}

fn sender(shape: ContactShape, tags: &[&str]) -> ContactSender {
    ContactSender {
        volume: vol(shape),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        local_only: false,
    }
}

fn receiver(shape: ContactShape, kind: ReceiverKind) -> ContactReceiver {
    ContactReceiver {
        volume: vol(shape),
        tags: vec!["Hand".into()],
        parameter: None,
        kind,
        allow_self: true,
        allow_others: true,
        local_only: false,
        min_velocity: 0.0,
        face: false,
    }
}

/// An avatar of one root node carrying `senders` and `receivers`.
fn avatar(senders: Vec<ContactSender>, receivers: Vec<ContactReceiver>) -> Document {
    Document {
        hierarchy: Hierarchy {
            nodes: vec![Node {
                name: "Root".into(),
                parent: None,
                rest: Transform::IDENTITY,
                active: true,
            }],
        },
        contacts: Contacts { senders, receivers },
        ..Document::default()
    }
}

/// Avatars on a client, each with one root node placed by the test.
struct Scene {
    rigs: Vec<ContactRig>,
    states: Vec<ContactState>,
    poses: Vec<Pose>,
    active: Vec<bool>,
    local: Vec<bool>,
}

impl Scene {
    fn new(avatars: &[Document]) -> Self {
        let rigs: Vec<ContactRig> = avatars.iter().map(ContactRig::new).collect();
        Self {
            states: rigs.iter().map(ContactState::new).collect(),
            poses: vec![Pose::IDENTITY; rigs.len()],
            active: vec![true; rigs.len()],
            local: vec![false; rigs.len()],
            rigs,
        }
    }

    fn at(&mut self, avatar: usize, pos: Vec3) -> &mut Self {
        self.poses[avatar].pos = pos;
        self
    }

    fn run_with(&mut self, permits: impl Fn(u64, u64) -> bool, dt: f32) -> Vec<Vec<f32>> {
        let mut ps: Vec<Participant> = self
            .rigs
            .iter()
            .zip(&mut self.states)
            .enumerate()
            .map(|(i, (rig, state))| Participant {
                id: 100 + i as u64,
                rig,
                state,
                world: std::slice::from_ref(&self.poses[i]),
                drawn: None,
                active: std::slice::from_ref(&self.active[i]),
                local: self.local[i],
            })
            .collect();
        step(&mut ps, permits, dt);
        self.states.iter().map(|s| s.values().to_vec()).collect()
    }

    fn run(&mut self) -> Vec<Vec<f32>> {
        self.run_with(|_, _| true, 1.0 / 60.0)
    }

    /// Avatar 0's first receiver after one frame.
    fn value(&mut self) -> f32 {
        self.run()[0][0]
    }

    /// Avatar 0's first receiver after two frames: Proximity counts a sender from its second frame of contact (ADR
    /// 0047).
    fn settled(&mut self) -> f32 {
        self.run();
        self.value()
    }
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-5, "{a} != {b}");
}

/// Avatar 0: one receiver at the origin. Avatar 1: one `Hand` sender of radius `rs` at `x` on the X axis.
fn pair(r: ContactReceiver, rs: f32, x: f32) -> Scene {
    let mut s = Scene::new(&[
        avatar(vec![], vec![r]),
        avatar(vec![sender(sphere(rs), &["Hand"])], vec![]),
    ]);
    s.at(1, [x, 0.0, 0.0]);
    s
}

#[test]
fn constant_is_one_while_overlapping() {
    let r = || receiver(sphere(0.15), ReceiverKind::Constant);
    // Radii sum to 0.2.
    close(pair(r(), 0.05, 0.19).value(), 1.0);
    close(pair(r(), 0.05, 0.21).value(), 0.0);
    // Touching counts (sums exact in binary).
    close(
        pair(receiver(sphere(0.25), ReceiverKind::Constant), 0.25, 0.5).value(),
        1.0,
    );
    // Stays 1 on later frames, drops when the sender leaves.
    let mut s = pair(r(), 0.05, 0.1);
    close(s.value(), 1.0);
    close(s.value(), 1.0);
    close(s.at(1, [0.5, 0.0, 0.0]).value(), 0.0);
}

#[test]
fn proximity_measures_the_senders_closest_point_against_the_receiver_radius() {
    let r = || receiver(sphere(0.2), ReceiverKind::Proximity);
    // Sender surface 0.1 from the centre of a 0.2 receiver: 1 - 0.1 / 0.2.
    close(pair(r(), 0.05, 0.15).settled(), 0.5);
    // Surface at or past the centre.
    close(pair(r(), 0.05, 0.05).settled(), 1.0);
    close(pair(r(), 0.05, 0.0).settled(), 1.0);
    // Just touching the edge, and outside.
    close(pair(r(), 0.05, 0.25).settled(), 0.0);
    close(pair(r(), 0.05, 0.3).settled(), 0.0);
}

#[test]
fn proximity_takes_the_closest_sender() {
    let mut s = Scene::new(&[
        avatar(vec![], vec![receiver(sphere(0.2), ReceiverKind::Proximity)]),
        avatar(vec![sender(sphere(0.05), &["Hand"])], vec![]),
        avatar(vec![sender(sphere(0.05), &["Hand"])], vec![]),
    ]);
    s.at(1, [0.15, 0.0, 0.0]).at(2, [0.0, -0.1, 0.0]);
    // 0.5 and 1 - 0.05 / 0.2.
    close(s.settled(), 0.75);
}

#[test]
fn capsules_are_segments_with_a_radius() {
    // Height 1 with radius 0.1: core from y = -0.4 to 0.4.
    let cap = ContactShape::Capsule {
        radius: 0.1,
        height: 1.0,
    };
    let r = || receiver(cap, ReceiverKind::Constant);
    let at = |p: Vec3| {
        let mut s = pair(r(), 0.05, 0.0);
        s.at(1, p).value()
    };
    close(at([0.149, 0.3, 0.0]), 1.0);
    close(at([0.151, 0.3, 0.0]), 0.0);
    close(at([0.0, 0.549, 0.0]), 1.0);
    close(at([0.0, 0.551, 0.0]), 0.0);
    // The volume rotation turns the core onto X.
    let mut turned = r();
    turned.volume.rotation = euler_to_quat([0.0, 0.0, 90.0]);
    close(pair(turned.clone(), 0.05, 0.549).value(), 1.0);
    let mut s = pair(turned, 0.05, 0.0);
    close(s.at(1, [0.0, 0.3, 0.0]).value(), 0.0);
    // Proximity against a capsule measures to its core segment.
    let mut s = pair(receiver(cap, ReceiverKind::Proximity), 0.05, 0.0);
    close(s.at(1, [0.1, 0.4, 0.0]).settled(), 0.5);
}

#[test]
fn tags_need_one_case_sensitive_match_among_the_first_sixteen() {
    let with = |tags: &[&str], shared: &[&str]| {
        let mut r = receiver(sphere(0.1), ReceiverKind::Constant);
        r.tags = shared.iter().map(|t| t.to_string()).collect();
        let mut s = Scene::new(&[avatar(vec![], vec![r]), avatar(vec![sender(sphere(0.1), tags)], vec![])]);
        s.value()
    };
    close(with(&["Hand"], &["Hand"]), 1.0);
    close(with(&["hand"], &["Hand"]), 0.0);
    close(with(&["Foot", "Head"], &["Torso", "Head"]), 1.0);
    close(with(&["Foot"], &["Head"]), 0.0);
    close(with(&[], &["Head"]), 0.0);
    let many: Vec<String> = (0..17).map(|i| format!("T{i:02}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    close(with(&many, &["T15"]), 1.0);
    close(with(&many, &["T16"]), 0.0);
}

#[test]
fn allow_self_and_allow_others_filter_by_avatar() {
    let one = |allow_self: bool| {
        let mut r = receiver(sphere(0.1), ReceiverKind::Constant);
        r.allow_self = allow_self;
        Scene::new(&[avatar(vec![sender(sphere(0.1), &["Hand"])], vec![r])]).value()
    };
    close(one(true), 1.0);
    close(one(false), 0.0);

    let mut r = receiver(sphere(0.1), ReceiverKind::Constant);
    r.allow_others = false;
    close(pair(r, 0.1, 0.0).value(), 0.0);
}

#[test]
fn permits_gate_other_avatars_only() {
    let mut r = receiver(sphere(0.1), ReceiverKind::Constant);
    r.allow_others = true;
    let mut s = Scene::new(&[
        avatar(vec![sender(sphere(0.1), &["Hand"])], vec![r.clone()]),
        avatar(vec![sender(sphere(0.1), &["Hand"])], vec![r]),
    ]);
    // Avatar 101 accepts nobody: its own sender still counts; avatar 100 accepts 101.
    let asked = std::cell::RefCell::new(Vec::new());
    let v = s.run_with(
        |rec, snd| {
            asked.borrow_mut().push((rec, snd));
            rec == 100
        },
        1.0 / 60.0,
    );
    assert_eq!(v, [[1.0], [1.0]]);
    let mut asked = asked.into_inner();
    asked.sort();
    assert_eq!(asked, [(100, 101), (101, 100)]);

    // Without its own sender, avatar 101 now sees nothing.
    let mut r = receiver(sphere(0.1), ReceiverKind::Constant);
    r.allow_self = false;
    let mut s = Scene::new(&[
        avatar(vec![sender(sphere(0.1), &["Hand"])], vec![]),
        avatar(vec![], vec![r]),
    ]);
    assert_eq!(s.run_with(|rec, _| rec != 101, 1.0 / 60.0)[1], [0.0]);
}

#[test]
fn local_only_contacts_exist_only_on_the_owners_client() {
    // A local-only receiver on a remote avatar is not evaluated; on the local avatar it is.
    let mut r = receiver(sphere(0.1), ReceiverKind::Constant);
    r.local_only = true;
    let mut s = pair(r.clone(), 0.1, 0.0);
    close(s.value(), 0.0);
    let mut s = pair(r, 0.1, 0.0);
    s.local[0] = true;
    close(s.value(), 1.0);

    // A local-only sender on a remote avatar does not exist; on the local avatar it reaches remote receivers too.
    let mut snd = sender(sphere(0.1), &["Hand"]);
    snd.local_only = true;
    let r = receiver(sphere(0.1), ReceiverKind::Constant);
    let mut s = Scene::new(&[avatar(vec![], vec![r.clone()]), avatar(vec![snd.clone()], vec![])]);
    close(s.value(), 0.0);
    let mut s = Scene::new(&[avatar(vec![], vec![r]), avatar(vec![snd], vec![])]);
    s.local[1] = true;
    close(s.value(), 1.0);
}

#[test]
fn inactive_nodes_have_no_contacts() {
    let mut s = pair(receiver(sphere(0.1), ReceiverKind::Constant), 0.1, 0.0);
    s.active[1] = false;
    close(s.value(), 0.0);
    s.active[1] = true;
    close(s.value(), 1.0);
    s.active[0] = false;
    close(s.value(), 0.0);
}

#[test]
fn scale_grows_volumes_up_to_the_caps() {
    // Scale 2: receiver radius 0.2, sender 0.2 (sender avatar unscaled radius 0.1, scaled too).
    let mut s = pair(receiver(sphere(0.1), ReceiverKind::Constant), 0.1, 0.39);
    s.poses[0].scale = 2.0;
    close(s.value(), 0.0);
    s.poses[1].scale = 2.0;
    close(s.value(), 1.0);

    // Radius 2 at scale 2 clamps to 3: a 0.5 sender touches at 3.5, not 3.6.
    let mut s = pair(receiver(sphere(2.0), ReceiverKind::Constant), 0.5, 3.5);
    s.poses[0].scale = 2.0;
    close(s.value(), 1.0);
    let mut s = pair(receiver(sphere(2.0), ReceiverKind::Constant), 0.5, 3.6);
    s.poses[0].scale = 2.0;
    close(s.value(), 0.0);

    // Height 8 clamps to 6: radius 0.1, core to y = 2.9; a 0.1 sender reaches it up to 3.1.
    let cap = ContactShape::Capsule {
        radius: 0.1,
        height: 8.0,
    };
    let mut s = pair(receiver(cap, ReceiverKind::Constant), 0.1, 0.0);
    close(s.at(1, [0.0, 3.09, 0.0]).value(), 1.0);
    let mut s = pair(receiver(cap, ReceiverKind::Constant), 0.1, 0.0);
    close(s.at(1, [0.0, 3.11, 0.0]).value(), 0.0);
}

/// A mirrored prop's node has scale -1: its contacts are as large as on scale 1, boxes included (they panicked).
#[test]
fn contacts_on_mirrored_nodes_keep_their_size() {
    let cube = ContactShape::Box { size: [0.2; 3] };
    for shape in [sphere(0.1), cube] {
        for (x, touches) in [(0.19, 1.0), (0.21, 0.0)] {
            for (own, other) in [(-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                let mut s = pair(receiver(shape, ReceiverKind::Constant), 0.1, x);
                (s.poses[0].scale, s.poses[1].scale) = (own, other);
                close(s.value(), touches);
            }
        }
    }
}

/// A part and a hand that passes it, their contacts as frames of values: a receiver of every shape and kind on the part,
/// turned and set off from its node. The part hangs below a node with `side`'s rotation and scale; `mirrored` flips the
/// rest of the scene. With `drawn` off the contacts see poses only.
fn passes(side: ([f32; 4], Vec3), mirrored: bool, drawn: bool) -> Vec<Vec<f32>> {
    let flip = |v: Vec3| if mirrored { [-v[0], v[1], v[2]] } else { v };
    let shapes = [
        sphere(0.12),
        ContactShape::Capsule {
            radius: 0.06,
            height: 0.4,
        },
        ContactShape::Box { size: [0.1, 0.3, 0.2] },
    ];
    let kinds = [ReceiverKind::Constant, ReceiverKind::OnEnter, ReceiverKind::Proximity];
    let mut receivers = Vec::new();
    for shape in shapes {
        for (kind, face) in kinds
            .map(|k| (k, false))
            .into_iter()
            .chain([(ReceiverKind::Proximity, true)])
        {
            let mut r = receiver(shape, kind);
            r.face = face && matches!(shape, ContactShape::Box { .. });
            (r.volume.node, r.volume.position) = (2, [0.1, 0.15, -0.05]);
            r.volume.rotation = euler_to_quat([25.0, 40.0, 65.0]);
            receivers.push(r);
        }
    }
    let node = |parent, translation, turn, scale| Node {
        name: String::new(),
        parent,
        rest: Transform {
            translation,
            rotation: turn,
            scale,
        },
        active: true,
    };
    let mut part = avatar(vec![], receivers);
    part.hierarchy.nodes = vec![
        node(None, [0.0, 1.0, 0.0], IDENTITY, [1.0; 3]),
        node(Some(0), [0.0; 3], side.0, side.1),
        node(Some(1), [0.2, 0.1, 0.05], euler_to_quat([10.0, 30.0, 20.0]), [1.2; 3]),
    ];
    let hand = ContactShape::Capsule {
        radius: 0.03,
        height: 0.2,
    };
    let rigs = [
        ContactRig::new(&part),
        ContactRig::new(&avatar(vec![sender(hand, &["Hand"])], vec![])),
    ];
    let mut states = rigs.each_ref().map(ContactState::new);
    let parents: Vec<_> = part.hierarchy.nodes.iter().map(|n| n.parent).collect();
    let locals: Vec<_> = part.hierarchy.nodes.iter().map(|n| n.rest).collect();
    let turned = |[x, y, z, w]: [f32; 4]| if mirrored { [x, -y, -z, w] } else { [x, y, z, w] };
    // Where the middle of the receivers is in the scene that is not mirrored.
    let middle = {
        let mut plain = locals.clone();
        (plain[1].rotation, plain[1].scale) = (IDENTITY, [1.0; 3]);
        world_poses(&parents, Pose::IDENTITY, &plain)[2].point([0.1, 0.15, -0.05])
    };
    let mut seen = Vec::new();
    for f in 0..240 {
        let t = f as f32 / 60.0;
        let walk = Pose {
            pos: [0.3 * t, 0.0, 0.1 * t],
            rot: euler_to_quat([0.0, 40.0 * t, 0.0]),
            scale: 1.0,
        };
        let origin = Pose {
            pos: flip(walk.pos),
            rot: turned(walk.rot),
            scale: 1.0,
        };
        let mut world = world_poses(&parents, origin, &locals);
        let matrices = world_matrices(&parents, origin, &locals);
        for (p, m) in world.iter_mut().zip(&matrices) {
            p.pos = transform_point(m, [0.0; 3]);
        }
        let around = [0.25 * (5.0 * t).sin(), 0.3 * (3.1 * t).cos(), 0.2 * (7.3 * t).sin()];
        let hand = [Pose {
            pos: flip(add(walk.point(middle), around)),
            rot: turned(euler_to_quat([90.0 * t, 50.0 * t, 0.0])),
            scale: 1.0,
        }];
        let [a, b] = &mut states;
        let mut ps = [
            Participant {
                id: 1,
                rig: &rigs[0],
                state: a,
                world: &world,
                drawn: drawn.then_some(Drawn {
                    parents: &parents,
                    locals: &locals,
                    matrices: &matrices,
                }),
                active: &[true; 3],
                local: true,
            },
            Participant {
                id: 2,
                rig: &rigs[1],
                state: b,
                world: &hand,
                drawn: None,
                active: &[true],
                local: true,
            },
        ];
        step(&mut ps, |_, _| true, 1.0 / 60.0);
        seen.push(states[0].values().to_vec());
    }
    seen
}

/// Three ways to write the same mirror image: its contacts touch as the part's do in the mirror (ADR 0200).
#[test]
fn a_mirrored_parts_contacts_touch_as_the_mirror_image() {
    let want = passes((IDENTITY, [1.0; 3]), false, true);
    for i in 0..want[0].len() {
        let some = want.iter().filter(|v| v[i] > 0.0).count();
        assert!((1..200).contains(&some), "receiver {i} touched in {some} frames");
    }
    for mirror in [
        (IDENTITY, [-1.0, 1.0, 1.0]),
        (euler_to_quat([0.0, 0.0, 180.0]), [1.0, -1.0, 1.0]),
        (euler_to_quat([180.0, 0.0, 0.0]), [-1.0; 3]),
    ] {
        let got = passes(mirror, true, true);
        for (f, (a, b)) in got.iter().zip(&want).enumerate() {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                assert!((a - b).abs() < 1e-3, "{mirror:?}, frame {f}, receiver {i}: {a} for {b}");
            }
        }
    }
    // A node scaled by -1 on every axis needs no matrices: its avatar may have none.
    let flipped = (euler_to_quat([180.0, 0.0, 0.0]), [-1.0; 3]);
    for (a, b) in passes(flipped, true, false).iter().flatten().zip(want.iter().flatten()) {
        assert!((a - b).abs() < 1e-3, "without matrices: {a} for {b}");
    }
    // Nodes without such a scale above them keep their bits.
    let bits = |v: Vec<Vec<f32>>| -> Vec<u32> { v.into_iter().flatten().map(f32::to_bits).collect() };
    assert_eq!(bits(want), bits(passes((IDENTITY, [1.0; 3]), false, false)));
}

/// Below a node scaled by axis a contact is where its offset is drawn, and a capsule lies along its drawn axis.
#[test]
fn a_contact_below_an_uneven_scale_is_where_it_is_drawn() {
    let (parents, locals) = (
        [None, Some(0)],
        [
            Transform {
                scale: [1.0, 3.0, 0.5],
                ..Transform::IDENTITY
            },
            Transform {
                rotation: euler_to_quat([20.0, 30.0, 40.0]),
                ..Transform::IDENTITY
            },
        ],
    );
    let origin = Pose {
        pos: [5.0, 1.0, -3.0],
        ..Pose::IDENTITY
    };
    let (world, matrices) = (
        world_poses(&parents, origin, &locals),
        world_matrices(&parents, origin, &locals),
    );
    let (offset, turn) = ([0.1, 0.2, 0.3], euler_to_quat([0.0, 0.0, 70.0]));
    let centre = transform_point(&matrices[1], offset);
    let along = sub(
        transform_point(&matrices[1], add(offset, rotate(turn, [0.0, 1.0, 0.0]))),
        centre,
    );
    // The capsule's end is 0.5 from its middle.
    let end = add(centre, scale(along, 0.5 / length(along)));
    let mut r = receiver(
        ContactShape::Capsule {
            radius: 0.01,
            height: 1.0,
        },
        ReceiverKind::Constant,
    );
    (r.volume.node, r.volume.position, r.volume.rotation) = (1, offset, turn);
    let rigs = [
        ContactRig::new(&avatar(vec![], vec![r])),
        ContactRig::new(&avatar(vec![sender(sphere(0.01), &["Hand"])], vec![])),
    ];
    for (at, touches) in [
        (centre, 1.0),
        (end, 1.0),
        (add(centre, scale(along, 0.55 / length(along))), 0.0),
    ] {
        let mut states = rigs.each_ref().map(ContactState::new);
        let [a, b] = &mut states;
        let hand = [Pose {
            pos: at,
            ..Pose::IDENTITY
        }];
        let mut ps = [
            Participant {
                id: 1,
                rig: &rigs[0],
                state: a,
                world: &world,
                drawn: Some(Drawn {
                    parents: &parents,
                    locals: &locals,
                    matrices: &matrices,
                }),
                active: &[true; 2],
                local: true,
            },
            Participant {
                id: 2,
                rig: &rigs[1],
                state: b,
                world: &hand,
                drawn: None,
                active: &[true],
                local: true,
            },
        ];
        step(&mut ps, |_, _| true, 1.0 / 60.0);
        close(states[0].values()[0], touches);
    }
}

/// Validation keeps rotations of contacts unit, but the node's may be off: it turns the shape and never stretches it.
#[test]
fn a_long_rotation_does_not_stretch_a_contact() {
    let mut s = pair(
        receiver(ContactShape::Box { size: [0.2; 3] }, ReceiverKind::Constant),
        0.1,
        0.21,
    );
    s.poses[0].rot = [0.0, 0.0, 0.0, 100.0];
    close(s.value(), 0.0);
    s.at(1, [0.19, 0.0, 0.0]);
    close(s.value(), 1.0);
}

/// An avatar whose bones overflowed is nowhere, so it touches nobody.
#[test]
fn contacts_at_no_place_touch_nothing() {
    let mut s = pair(receiver(sphere(3.0), ReceiverKind::Constant), 3.0, f32::NAN);
    close(s.value(), 0.0);
}

#[test]
fn on_enter_fires_once_per_entry() {
    let mut s = pair(receiver(sphere(0.1), ReceiverKind::OnEnter), 0.05, 1.0);
    close(s.value(), 0.0);
    close(s.at(1, [0.1, 0.0, 0.0]).value(), 1.0);
    close(s.value(), 0.0);
    close(s.at(1, [0.05, 0.0, 0.0]).value(), 0.0);
    close(s.at(1, [1.0, 0.0, 0.0]).value(), 0.0);
    close(s.at(1, [0.0, 0.0, 0.0]).value(), 1.0);

    // Senders enter on their own: a second one entering while the first stays fires again.
    let mut s = Scene::new(&[
        avatar(vec![], vec![receiver(sphere(0.1), ReceiverKind::OnEnter)]),
        avatar(vec![sender(sphere(0.05), &["Hand"])], vec![]),
        avatar(vec![sender(sphere(0.05), &["Hand"])], vec![]),
    ]);
    s.at(2, [1.0, 0.0, 0.0]);
    close(s.value(), 1.0);
    close(s.value(), 0.0);
    close(s.at(2, [0.0, 0.1, 0.0]).value(), 1.0);

    // Overlapping on the first frame counts as entering.
    close(
        pair(receiver(sphere(0.1), ReceiverKind::OnEnter), 0.05, 0.0).value(),
        1.0,
    );
}

#[test]
fn on_enter_needs_the_relative_speed() {
    let r = |min: f32| {
        let mut r = receiver(sphere(0.1), ReceiverKind::OnEnter);
        r.min_velocity = min;
        r
    };
    let dt = 0.1;
    // The sender moves 0.4 m in 0.1 s: 4 m/s.
    let enter = |min: f32| {
        let mut s = pair(r(min), 0.05, 0.5);
        s.run_with(|_, _| true, dt);
        s.at(1, [0.1, 0.0, 0.0]).run_with(|_, _| true, dt)[0][0]
    };
    close(enter(3.0), 1.0);
    close(enter(5.0), 0.0);

    // A slow entry is used up: staying inside does not fire later.
    let mut s = pair(r(5.0), 0.05, 0.5);
    s.run_with(|_, _| true, dt);
    s.at(1, [0.1, 0.0, 0.0]).run_with(|_, _| true, dt);
    close(s.at(1, [0.0, 0.0, 0.0]).run_with(|_, _| true, dt)[0][0], 0.0);

    // The receiver moving onto a still sender counts the same.
    let mut s = pair(r(3.0), 0.05, 0.0);
    s.at(0, [-0.5, 0.0, 0.0]).run_with(|_, _| true, dt);
    close(s.at(0, [-0.1, 0.0, 0.0]).run_with(|_, _| true, dt)[0][0], 1.0);

    // Both moving +X fast (10 and 8 m/s), closing at 2 m/s: too slow for 3.
    let mut s = pair(r(3.0), 0.05, 0.3);
    s.run_with(|_, _| true, dt);
    s.at(0, [1.0, 0.0, 0.0]).at(1, [1.1, 0.0, 0.0]);
    close(s.run_with(|_, _| true, dt)[0][0], 0.0);

    // No speed on the first frame.
    close(pair(r(0.1), 0.05, 0.0).value(), 0.0);
}

/// What was switched off has no speed on the frame it comes back, however far it went meanwhile and however fast the
/// avatar walks: standing inside a receiver it did not enter it at speed.
#[test]
fn a_contact_switched_on_again_has_no_speed() {
    for (off, still) in [(1, true), (1, false), (0, true), (0, false)] {
        let mut r = receiver(sphere(0.1), ReceiverKind::OnEnter);
        r.min_velocity = 1.0;
        let mut s = pair(r, 0.1, 0.0);
        for f in 0..130 {
            s.active[off] = !(5..125).contains(&f);
            // 2 m in a second, then still for ten frames, or on at 2 m/s.
            let end = if still { 60.0 } else { 130.0 };
            let x = (f as f32 - 55.0).clamp(0.0, end) / 30.0;
            assert_eq!(
                s.at(0, [x, 0.0, 0.0]).at(1, [x, 0.0, 0.0]).value(),
                0.0,
                "{off} off, frame {f}"
            );
        }
    }
}

#[test]
fn the_grid_finds_pairs_across_cell_boundaries() {
    for (r, x) in [(0.99, 1.01), (-0.01, 0.01), (-1.0, -0.99), (2.98, 3.01), (0.5, 0.5)] {
        let mut s = pair(receiver(sphere(0.02), ReceiverKind::Constant), 0.02, x);
        s.at(0, [r, r, r]).at(1, [x, r, r]);
        close(s.value(), 1.0);
    }
}

#[test]
fn the_grid_matches_brute_force() {
    // 40 avatars, each with a sender and a constant receiver of LCG-picked radii and places in an 8 m cube, the largest
    // over too many cells for the grid.
    let mut seed: u32 = 12345;
    let mut rand = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 24) as f32
    };
    let n = 40;
    let mut avatars = Vec::new();
    let mut place = Vec::new();
    for _ in 0..n {
        let rs = 0.05 + rand() * 1.5;
        let rr = 0.05 + rand() * 1.5;
        let mut r = receiver(sphere(rr), ReceiverKind::Constant);
        r.allow_self = false;
        avatars.push(avatar(vec![sender(sphere(rs), &["Hand"])], vec![r]));
        place.push(([rand() * 8.0 - 4.0, rand() * 8.0 - 4.0, rand() * 8.0 - 4.0], rs, rr));
    }
    let mut s = Scene::new(&avatars);
    for (i, (p, _, _)) in place.iter().enumerate() {
        s.at(i, *p);
    }
    let got = s.run();
    let mut hits = 0;
    for (i, (pi, _, rr)) in place.iter().enumerate() {
        let want = place.iter().enumerate().any(|(j, (pj, rs, _))| {
            let d = (0..3).map(|k| (pi[k] - pj[k]).powi(2)).sum::<f32>().sqrt();
            j != i && d <= rr + rs
        });
        hits += usize::from(want);
        assert_eq!(got[i][0], f32::from(u8::from(want)), "avatar {i}");
    }
    // The layout is neither empty nor saturated.
    assert!(hits > 5 && hits < n - 5, "{hits} hits");
}

#[test]
fn segment_distance_handles_parallel_crossing_and_degenerate_segments() {
    let d = segment_distance;
    close(d([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]), 1.0);
    close(d([0.0; 3], [1.0, 0.0, 0.0], [0.5, -1.0, 0.5], [0.5, 1.0, 0.5]), 0.5);
    close(d([0.0; 3], [1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [4.0, 0.0, 0.0]), 2.0);
    close(d([0.0; 3], [0.0; 3], [3.0, 4.0, 0.0], [3.0, 4.0, 0.0]), 5.0);
    close(d([0.0; 3], [0.0; 3], [-1.0, 1.0, 0.0], [1.0, 1.0, 0.0]), 1.0);
    close(
        d([2.0, 1.0, 0.0], [2.0, 3.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0]),
        2.0f32.sqrt(),
    );
}
