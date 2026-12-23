//! Automatic eyes on the frame schedule (ADR 0168): avatars blink and look at each other, and leave the eyes alone while
//! they are tracked, by the headset or by what the avatar's own parameters say, or animated.

use civbb_anim::action::part_index;
use civbb_anim::eyes::{HOLD, PAUSE};
use civbb_client::frame::Runtime;
use civbb_client::package::{Handle, Package};
use civbb_client::player::{Input, Player};
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::Pose;
use civbb_format::animator::{PosePart, PoseSource};
use civbb_format::math::Transform;
use civbb_format::state::{Entry, EntryKind};
use civbb_xr::{Poses, xr};

const DT: f32 = 1.0 / 60.0;

/// The lean avatar with eyes and a parameter that says they are tracked: its package, that entry, its left eye.
fn package(by_shapes: bool) -> (Handle, u32, usize) {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    let [left, _] = civbb_corpus::eyes::add(&mut doc, by_shapes);
    let entry = doc.state.entries.len() as u32;
    doc.state.entries.push(Entry {
        external: true,
        ..Entry::new("FT/EyeTrackingActive", EntryKind::Bool, 0.0)
    });
    (Package::new(doc, Vec::new()), entry, left as usize)
}

/// Two avatars 1.5 m apart, face to face, the second half a metre to the first one's left.
fn pair(package: &Handle, eyes: bool) -> Runtime {
    let mut runtime = Runtime::default();
    if eyes {
        runtime.add_eyes();
    }
    runtime.spawn_package(package, 0, true, Pose::IDENTITY);
    let opposite = Pose {
        pos: [0.5, 0.0, 1.5],
        rot: [0.0, 1.0, 0.0, 0.0],
        scale: 1.0,
    };
    runtime.spawn_package(package, 1, false, opposite);
    runtime
}

/// What the renderer reads of the `k`th avatar's eyes: its five eye shapes' weights and every local transform.
fn seen(runtime: &Runtime, k: usize) -> (Vec<f32>, Vec<Transform>) {
    let island = runtime.islands()[k];
    let mut weights = Vec::new();
    island.shape_weights(&mut weights);
    (weights[0][weights[0].len() - 5..].to_vec(), island.locals().to_vec())
}

#[test]
fn avatars_blink_and_look_at_each_other() {
    let (shapes, ..) = package(true);
    let mut runtime = pair(&shapes, true);
    let mut shut: [Vec<u32>; 2] = Default::default();
    for frame in 0..(60.0 / DT) as u32 {
        runtime.step(DT);
        for (k, shut) in shut.iter_mut().enumerate() {
            if seen(&runtime, k).0[0] == 1.0 {
                shut.push(frame);
            }
        }
    }
    for frames in &mut shut {
        frames.dedup_by(|b, a| *b - *a < 10);
        let most = 60.0 / PAUSE[0];
        assert!(
            frames.len() >= 9 && (frames.len() as f32) < most,
            "{} blinks in a minute",
            frames.len()
        );
    }
    assert_ne!(shut[0], shut[1], "each blinks at its own times");
    // The other is 18 to 20 degrees to the left of either: they stand opposite each other.
    for k in 0..2 {
        let [_, up, down, left, right] = seen(&runtime, k).0[..] else {
            panic!("five shapes")
        };
        assert!((0.55..0.75).contains(&left), "avatar {k} looks left: {left}");
        assert!(
            right == 0.0 && up < 0.02 && down < 0.02,
            "avatar {k}: {up} {down} {right}"
        );
    }
    let (bones, _, eye) = package(false);
    let (mut runtime, mut still) = (pair(&bones, true), pair(&bones, false));
    for _ in 0..120 {
        runtime.step(DT);
        still.step(DT);
    }
    let (got, rest) = (seen(&runtime, 0).1, seen(&still, 0).1);
    assert_ne!(got[eye], rest[eye], "the eye bone turned");
    assert_eq!(got[..eye], rest[..eye], "nothing else did");
}

/// Steps the avatars with and without automatic eyes for longer than any pause and expects the same eyes, `prepare`d
/// before each frame.
fn left_alone(mut prepare: impl FnMut(&mut Runtime), what: &str) {
    for by_shapes in [true, false] {
        let (package, ..) = package(by_shapes);
        let (mut on, mut off) = (pair(&package, true), pair(&package, false));
        for _ in 0..((PAUSE[1] + 2.0) / DT) as u32 {
            for runtime in [&mut on, &mut off] {
                prepare(runtime);
                runtime.step(DT);
            }
            assert_eq!(seen(&on, 1), seen(&off, 1), "{what}");
        }
    }
}

#[test]
fn eyes_the_avatar_says_are_tracked_or_animated_are_left_alone() {
    let (_, entry, _) = package(true);
    left_alone(
        |r| r.island_mut(1).set_param(entry, 1.0),
        "tracked, by the synced parameter",
    );
    let animate = |r: &mut Runtime| {
        let mut island = r.island_mut(1);
        let animator = island.animator_mut().expect("an animator");
        animator.pose_sources[part_index(PosePart::Eyes)] = PoseSource::Animation;
    };
    left_alone(animate, "animated");
}

#[test]
fn the_headsets_eye_tracking_stops_the_players_automatic_eyes() {
    let posef = |x: f32| xr::Posef {
        orientation: xr::Quaternionf {
            x,
            y: 0.0,
            z: 0.0,
            w: (1.0 - x * x).sqrt(),
        },
        position: xr::Vector3f { x: 0.0, y: 1.6, z: 0.0 },
    };
    // Without the tracking parameter: only the headset says it.
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    civbb_corpus::eyes::add(&mut doc, true);
    let package = Package::new(doc, Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_headset(Vr::default());
    runtime.add_eyes();
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    let mut closed = |tracked: bool, seconds: f32| {
        let mut frames = Vec::new();
        for _ in 0..(seconds / DT) as u32 {
            let mut input = runtime.world.resource_mut::<Input>();
            (input.forward, input.right) = (0.0, 0.0);
            runtime.world.insert_resource(HeadsetPoses(Poses {
                head: Some(posef(0.0)),
                gaze: tracked.then(|| posef(0.1)),
                ..Poses::default()
            }));
            runtime.step(DT);
            frames.push(seen(&runtime, 0).0.iter().any(|&w| w != 0.0));
        }
        frames
    };
    assert!(
        closed(false, PAUSE[1] + 1.0).contains(&true),
        "blinks without eye tracking"
    );
    assert!(!closed(true, 2.0 * PAUSE[1]).contains(&true), "still while tracked");
    let again = HOLD + PAUSE[0];
    assert!(
        !closed(false, again - 0.1).contains(&true),
        "a real blink loses the eyes for a moment"
    );
    assert!(closed(false, PAUSE[1] + 1.0).contains(&true), "blinks again");
}
