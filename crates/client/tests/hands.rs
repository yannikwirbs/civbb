//! Tracked hands (ADR 0129): OpenXR hand joints built from known joint angles (open, fist, point, peace) map to the
//! expected finger muscles and legacy gestures on either hand, a controller's grip carries to the wrist,
//! and on the frame schedule the tracked fingers replace the Gesture layer's on the avatar's finger bones.

use civbb_anim::defaults::apply;
use civbb_anim::frames::derive;
use civbb_anim::muscle::{HAND, HANDS};
use civbb_client::frame::Runtime;
use civbb_client::hands::{curled, muscles, pull, wrist};
use civbb_client::package::Package;
use civbb_client::player::{Input, Player};
use civbb_client::tracking::Trackers;
use civbb_client::vr::{self, HeadsetPoses, Vr};
use civbb_core::math::{from_to, mul, rotate};
use civbb_format::hierarchy::{BoneNode, HumanBone, Node};
use civbb_format::math::{Quat, Transform};
use civbb_format::state::{Entry, Platform};
use civbb_xr::{Fingers, Joints, Poses, xr};

/// A hand's joint angles in degrees: the thumb metacarpal across the palm and out of it, the thumb's two bends, then
/// per finger (index to little) the bend of each of its three joints and the first joint's sideways angle away from
/// the middle finger.
struct Shape {
    thumb: [f32; 4],
    fingers: [[f32; 4]; 4],
}

const OPEN: [f32; 4] = [0.0; 4];
const CURLED: [f32; 4] = [90.0, 90.0, 60.0, 0.0];
const FIST_THUMB: [f32; 4] = [15.0, 40.0, 50.0, 60.0];

fn shape(thumb: [f32; 4], fingers: [[f32; 4]; 4]) -> Shape {
    Shape { thumb, fingers }
}

fn about(axis: usize, deg: f32) -> Quat {
    let (s, c) = (deg.to_radians() / 2.0).sin_cos();
    let mut q = [0.0, 0.0, 0.0, c];
    q[axis] = s;
    q
}

fn posef(rot: Quat, pos: [f32; 3]) -> xr::Posef {
    xr::Posef {
        orientation: xr::Quaternionf {
            x: rot[0],
            y: rot[1],
            z: rot[2],
            w: rot[3],
        },
        position: xr::Vector3f {
            x: pos[0],
            y: pos[1],
            z: pos[2],
        },
    }
}

/// The joints of `shape` on the `right` hand or the left, wrist at `at` looking along -Z with the back of the hand up:
/// each joint's bone turns from its parent's sideways (about Y) and then bends towards the palm (about -X).
fn joints(shape: &Shape, right: bool, at: [f32; 3]) -> Joints {
    // +X is towards the thumb on the left hand, towards the little finger on the right.
    let thumbward = if right { -1.0 } else { 1.0 };
    let mut out = [posef([0.0, 0.0, 0.0, 1.0], at); 26];
    let [across, out_of, t2, t3] = shape.thumb.map(f32::to_radians);
    let d = [
        thumbward * across.sin() * out_of.cos(),
        -out_of.sin(),
        -across.cos() * out_of.cos(),
    ];
    let mut q = from_to([0.0, 0.0, -1.0], d);
    out[2] = posef(q, at);
    for (j, deg) in [(3, t2), (4, t3), (5, 0.0)] {
        q = mul(q, about(0, -deg.to_degrees()));
        out[j] = posef(q, at);
    }
    for (k, [b1, b2, b3, side]) in shape.fingers.into_iter().enumerate() {
        let base = 6 + 5 * k;
        let apart = if k < 2 { thumbward } else { -thumbward };
        let mut q = [0.0, 0.0, 0.0, 1.0];
        out[base] = posef(q, at);
        q = mul(q, mul(about(0, -b1), about(1, -apart * side)));
        out[base + 1] = posef(q, at);
        q = mul(q, about(0, -b2));
        out[base + 2] = posef(q, at);
        q = mul(q, about(0, -b3));
        out[base + 3] = posef(q, at);
        out[base + 4] = out[base + 3];
    }
    out
}

/// The muscles `shape` should give in Unity's default ranges, by hand (ADR 0129).
fn expected(shape: &Shape) -> [f32; HAND] {
    let [across, out_of, t2, t3] = shape.thumb;
    let mut m = [
        (across - 25.0) / 20.0,
        (out_of - 20.0) / 25.0,
        1.0 - t2 / 37.5,
        1.0 - t3 / 37.5,
    ]
    .to_vec();
    for ([b1, b2, b3, side], range) in shape.fingers.into_iter().zip([20.0, 7.5, 7.5, 20.0]) {
        m.extend([1.0 - b1 / 50.0, side / range, 1.0 - b2 / 45.0, 1.0 - b3 / 45.0]);
    }
    std::array::from_fn(|i| m[i].clamp(-1.0, 1.0))
}

fn assert_muscles(got: &[f32; HAND], want: &[f32; HAND], what: &str) {
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!((g - w).abs() < 1e-4, "{what}: muscle {i} is {g}, want {w}");
    }
}

#[test]
fn open_fist_point_and_peace_joints_give_their_muscles_and_gestures_on_either_hand() {
    let fist = shape(FIST_THUMB, [CURLED; 4]);
    let cases = [
        ("open", shape([45.0, 20.0, 0.0, 0.0], [OPEN; 4]), 2),
        ("fist", fist, 1),
        ("point", shape(FIST_THUMB, [OPEN, CURLED, CURLED, CURLED]), 3),
        (
            "peace",
            shape(FIST_THUMB, [[0.0, 0.0, 0.0, 10.0], OPEN, CURLED, CURLED]),
            4,
        ),
    ];
    for (name, shape, gesture) in &cases {
        let want = expected(shape);
        for right in [false, true] {
            let m = muscles(&joints(shape, right, [0.1, 1.2, -0.3]), right);
            assert_muscles(&m, &want, name);
            assert_eq!(vr::gesture(curled(&m)), *gesture, "{name}");
        }
    }
    // The spread is apart from the middle finger: half the index's 20 degree range.
    let peace = muscles(&joints(&cases[3].1, false, [0.0; 3]), false);
    assert!((peace[5] - 0.5).abs() < 1e-4);
    // A straight index finger pulls nothing; a fist (its last joint bent by only 60 degrees) most of the way.
    assert_eq!(pull(&muscles(&joints(&cases[0].1, false, [0.0; 3]), false)), 0.0);
    assert!(pull(&expected(&cases[1].1)) > 0.8);
}

#[test]
fn a_controllers_grip_carries_to_the_wrist_with_openxrs_grip_axes() {
    let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
    // Hands palm down, fingers ahead (-Z): +X out of the left palm (down) and into the right one (up); -Z through
    // the fist from the little finger to the thumb (+X on the left hand, -X on the right).
    for (right, q, x, thumbward) in [
        (false, [0.5, -0.5, -0.5, 0.5], [0.0, -1.0, 0.0], 1.0),
        (true, [0.5, 0.5, 0.5, 0.5], [0.0, 1.0, 0.0], -1.0),
    ] {
        assert!(near(rotate(q, [1.0, 0.0, 0.0]), x), "{right}");
        assert!(near(rotate(q, [0.0, 0.0, -1.0]), [thumbward, 0.0, 0.0]), "{right}");
        let [x, y, z, w] = q;
        let grip = xr::Posef {
            orientation: xr::Quaternionf { x, y, z, w },
            position: xr::Vector3f {
                x: 0.2,
                y: 1.1,
                z: -0.4,
            },
        };
        // The wrist in the hand joints' axes (-Z to the fingers, +Y out of the back), behind the grip and inside the
        // hand.
        let w = wrist(&grip, right);
        let o = w.orientation;
        assert!(
            near(rotate([o.x, o.y, o.z, o.w], [0.0, 0.0, -1.0]), [0.0, 0.0, -1.0]),
            "{right}"
        );
        assert!(
            near(rotate([o.x, o.y, o.z, o.w], [0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]),
            "{right}"
        );
        let p = w.position;
        assert!(
            (p.y - 1.1) > 0.0 && (p.z + 0.4) > 0.0 && (p.x - 0.2).abs() < 1e-6,
            "{right}: {p:?}"
        );
    }
}

/// The lean corpus avatar with index fingers, muscle frames, the built-in layers (ADR 0108) and the gesture
/// platform values, as a VR player.
fn player() -> Runtime {
    use HumanBone as H;
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let mut bones = Vec::new();
    let fingers = [
        (
            H::LeftHand,
            1.0,
            [H::LeftIndexProximal, H::LeftIndexIntermediate, H::LeftIndexDistal],
        ),
        (
            H::RightHand,
            -1.0,
            [H::RightIndexProximal, H::RightIndexIntermediate, H::RightIndexDistal],
        ),
    ];
    for (hand, side, phalanges) in fingers {
        let h = doc.avatar().and_then(|a| a.humanoid.as_ref()).expect("a humanoid");
        let mut parent = h.node(hand).expect("hands");
        for (k, bone) in phalanges.into_iter().map(Some).chain([None]).enumerate() {
            let x = if k == 0 { 0.08 } else { 0.03 };
            doc.hierarchy.nodes.push(Node {
                name: format!("{bone:?}{parent}"),
                parent: Some(parent),
                rest: Transform {
                    translation: [side * x, 0.0, 0.0],
                    ..Transform::default()
                },
                active: true,
            });
            parent = (doc.hierarchy.nodes.len() - 1) as u32;
            if let Some(bone) = bone {
                bones.push(BoneNode { bone, node: parent });
            }
        }
    }
    let hierarchy = doc.hierarchy.clone();
    let h = (doc.avatar_mut().and_then(|a| a.humanoid.as_mut())).expect("a humanoid");
    h.bones.extend(bones);
    h.muscle_frames = derive(&hierarchy, h);
    let entries = [Platform::VrMode, Platform::GestureLeft, Platform::GestureRight];
    (doc.state.entries).extend(entries.map(|p| Entry::new(p.name(), p.kind(), 0.0)));
    assert!(apply(&mut doc));
    let package = Package::new(doc, Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_headset(Vr::default());
    let e = runtime.spawn_package(&package, 0, true, civbb_core::math::Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime
}

#[test]
fn tracked_fingers_replace_the_gesture_layers_on_the_finger_bones() {
    let mut runtime = player();
    let fist = shape(FIST_THUMB, [CURLED; 4]);
    let open = shape([45.0, 20.0, 0.0, 0.0], [OPEN; 4]);
    // Controllers down: the left hand tracked as a fist, the right as an open hand, no grips.
    let poses = Poses {
        head: Some(posef([0.0, 0.0, 0.0, 1.0], [0.0, 1.6, 0.0])),
        hands: [
            Some(joints(&fist, false, [-0.3, 1.2, -0.2])),
            Some(joints(&open, true, [0.3, 1.2, -0.2])),
        ],
        ..Poses::default()
    };
    for _ in 0..30 {
        let mut input = runtime.world.resource_mut::<Input>();
        (input.forward, input.right) = (0.0, 0.0);
        runtime.world.insert_resource(HeadsetPoses(poses));
        runtime.step(1.0 / 60.0);
    }
    assert_eq!(runtime.world.resource::<Input>().gestures, [1, 2]);
    let island = runtime.island_mut(0);
    let controller = island.model().controller().expect("an animator");
    let rig = controller.bound.rig.as_ref().expect("muscle frames");
    let locals = island.locals();
    let got = rig.muscles(|n| locals[n as usize].rotation);
    // The index finger's muscles of each hand (its first joint's stretch and spread, then the other two joints).
    for (right, shape) in [(false, &fist), (true, &open)] {
        let first = HANDS[usize::from(right)];
        let index: [f32; 4] = std::array::from_fn(|i| got[first + 4 + i]);
        let want = expected(shape);
        for (g, w) in index.iter().zip(&want[4..8]) {
            assert!(
                (g - w).abs() < 1e-3,
                "right {right}: index {index:?}, want {:?}",
                &want[4..8]
            );
        }
    }
}

fn fist() -> Shape {
    shape(FIST_THUMB, [CURLED; 4])
}

fn open() -> Shape {
    shape([45.0, 20.0, 0.0, 0.0], [OPEN; 4])
}

/// The right hand's frame: its controller and its joints; returns whether it is closed and its gesture's weight.
fn right(runtime: &mut Runtime, fingers: Option<Fingers>, joints: Option<Joints>) -> (bool, f32) {
    let poses = Poses {
        head: Some(posef([0.0, 0.0, 0.0, 1.0], [0.0, 1.6, 0.0])),
        hands: [None, joints],
        fingers: [None, fingers],
        ..Poses::default()
    };
    runtime.world.insert_resource(HeadsetPoses(poses));
    runtime.step(1.0 / 60.0);
    let input = runtime.world.resource::<Input>();
    let closed = input.grips.expect("a headset")[1];
    (closed, input.weights.expect("a headset")[1])
}

#[test]
fn a_silent_controller_beside_tracked_joints_gives_way() {
    let mut runtime = player();
    let silent = Some(Fingers::default());
    let at = |s: &Shape| Some(joints(s, true, [0.3, 1.2, -0.2]));
    assert!(!right(&mut runtime, silent, at(&open())).0);
    let (closed, weight) = right(&mut runtime, silent, at(&fist()));
    assert!(closed && weight > 0.8, "{closed} {weight}");
    // Lost joints leave it as it was.
    assert!(right(&mut runtime, silent, None).0);
    assert!(!right(&mut runtime, silent, at(&open())).0);
}

#[test]
fn an_index_controllers_curled_joints_close_nothing() {
    let mut runtime = player();
    let silent = Some(Fingers::default());
    let curled = Some(joints(&fist(), true, [0.3, 1.2, -0.2]));
    for _ in 0..3 {
        assert!(!right(&mut runtime, silent, curled).0);
    }
    let squeeze = Some(Fingers {
        squeeze: 1.0,
        ..Fingers::default()
    });
    assert!(right(&mut runtime, squeeze, curled).0);
    assert!(!right(&mut runtime, silent, curled).0);
}

#[test]
fn a_controller_that_speaks_is_believed_at_once() {
    let mut runtime = player();
    let silent = Some(Fingers::default());
    let at = |s: &Shape| Some(joints(s, true, [0.3, 1.2, -0.2]));
    right(&mut runtime, silent, at(&open()));
    assert!(right(&mut runtime, silent, at(&fist())).0);
    let touch = Some(Fingers {
        thumb: true,
        ..Fingers::default()
    });
    assert!(!right(&mut runtime, touch, at(&fist())).0);
}

#[test]
fn a_hand_that_lost_tracking_open_has_to_open_once_more() {
    let mut runtime = player();
    let at = |s: &Shape| Some(joints(s, true, [0.3, 1.2, -0.2]));
    // The controller is put down: all is gone for a moment, then the joints of a curled hand are there.
    for fingers in [None, Some(Fingers::default())] {
        right(&mut runtime, Some(Fingers::default()), at(&open()));
        right(&mut runtime, None, None);
        assert!(!right(&mut runtime, fingers, at(&fist())).0, "{fingers:?}");
        right(&mut runtime, fingers, at(&open()));
        assert!(right(&mut runtime, fingers, at(&fist())).0, "{fingers:?}");
        right(&mut runtime, fingers, at(&open()));
    }
}

/// A frame of `dt` seconds with the right hand's joints of `shape`, or without joints; returns what the avatar gets.
fn shown(runtime: &mut Runtime, shape: Option<&Shape>, dt: f32) -> Option<[f32; HAND]> {
    let poses = Poses {
        head: Some(posef([0.0, 0.0, 0.0, 1.0], [0.0, 1.6, 0.0])),
        hands: [None, shape.map(|s| joints(s, true, [0.3, 1.2, -0.2]))],
        fingers: [None, Some(Fingers::default())],
        ..Poses::default()
    };
    runtime.world.insert_resource(HeadsetPoses(poses));
    runtime.step(dt);
    runtime.world.resource::<Trackers>().fingers[1]
}

/// An open hand with its thumb's metacarpal `across` the palm and `out` of it, degrees.
fn thumb(across: f32, out: f32) -> Shape {
    shape([across, out, 0.0, 0.0], [OPEN; 4])
}

const FRAMES: [f32; 3] = [1.0 / 120.0, 1.0 / 72.0, 1.0 / 45.0];

#[test]
fn a_thumb_base_that_flips_turns_no_faster_than_a_thumb() {
    // Across the palm and out of it: the muscle, its degrees per unit, and the two poses.
    let cases = [
        (0, 20.0, thumb(5.0, 20.0), thumb(35.0, 20.0)),
        (1, 25.0, thumb(45.0, 0.0), thumb(45.0, 30.0)),
    ];
    for (muscle, unit, from, to) in &cases {
        let (muscle, unit) = (*muscle, *unit);
        let mut runtime = player();
        let mut was = shown(&mut runtime, Some(from), FRAMES[0]).expect("joints")[muscle];
        for target in [to, from] {
            let want = expected(target)[muscle];
            let mut time = 0.0;
            for dt in FRAMES.into_iter().cycle().take(12) {
                let now = shown(&mut runtime, Some(target), dt).expect("joints")[muscle];
                let turned = (now - was).abs() * unit;
                assert!(
                    turned <= 400.0 * dt + 0.01,
                    "muscle {muscle}: {turned} degrees in {dt} s"
                );
                assert!(dt > 1.0 / 60.0 || turned <= 8.0, "muscle {muscle}: {turned} degrees");
                was = now;
                time += dt;
                if time >= 0.08 {
                    assert!((now - want).abs() * unit < 0.1, "muscle {muscle}: {now} after {time} s");
                }
            }
        }
    }
}

#[test]
fn a_thumb_that_moves_slowly_is_as_tracked() {
    let mut runtime = player();
    let mut time = 0.0;
    shown(&mut runtime, Some(&thumb(5.0, 0.0)), FRAMES[0]);
    for dt in FRAMES.into_iter().cycle().take(9) {
        time += dt;
        let at = thumb(5.0 + 300.0 * time, 300.0 * time);
        let got = shown(&mut runtime, Some(&at), dt).expect("joints");
        assert_muscles(&got, &muscles(&joints(&at, true, [0.3, 1.2, -0.2]), true), "slow");
    }
}

#[test]
fn a_fist_is_as_quick_as_the_joints() {
    let mut runtime = player();
    shown(&mut runtime, Some(&open()), FRAMES[1]);
    let got = shown(&mut runtime, Some(&fist()), FRAMES[1]).expect("joints");
    let raw = muscles(&joints(&fist(), true, [0.3, 1.2, -0.2]), true);
    assert_eq!(got[2..], raw[2..]);
    let input = runtime.world.resource::<Input>();
    assert_eq!(input.gestures[1], 1);
    assert!(input.grips.expect("a headset")[1]);
    assert!((input.weights.expect("a headset")[1] - pull(&raw)).abs() < 1e-6);
}

#[test]
fn a_hand_that_comes_back_is_where_it_is() {
    let mut runtime = player();
    shown(&mut runtime, Some(&thumb(5.0, 20.0)), FRAMES[0]);
    assert!(shown(&mut runtime, None, FRAMES[0]).is_none());
    let got = shown(&mut runtime, Some(&thumb(35.0, 20.0)), FRAMES[0]).expect("joints");
    assert!((got[0] - 0.5).abs() < 1e-4, "{}", got[0]);
}
