//! Automatic eyes on the frame schedule (ADR 0168): avatars blink and look at each other, leave the eyes alone while they
//! are animated or tracked by what the avatar's own parameters say, and follow the user's own eyes while the headset tracks
//! them, for this client and for another (ADR 0177).

use std::cell::Cell;
use std::time::{Duration, Instant};

use civbb_anim::action::part_index;
use civbb_anim::eyes::{HOLD, PAUSE};
use civbb_client::frame::Runtime;
use civbb_client::net::remote::{Library, RemotePlayer};
use civbb_client::net::{Connect, Link, Network};
use civbb_client::package::{self, Handle, Package};
use civbb_client::player::{Input, Player};
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::Pose;
use civbb_format::animator::{PosePart, PoseSource};
use civbb_format::math::Transform;
use civbb_format::state::{Entry, EntryKind};
use civbb_node::{Config, Node};
use civbb_protocol::InstanceId;
use civbb_xr::xr::sys::FaceExpression2FB as F;
use civbb_xr::{Face, Poses, xr};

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

/// The lean avatar with eyes moved by shapes and no parameter that says they are tracked.
fn plain() -> Handle {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    civbb_corpus::eyes::add(&mut doc, true);
    let id = package::generated_id(&doc);
    Package::named(doc, Vec::new(), Some(id))
}

/// A headset looking ahead, its user's eyes turned by the quaternion `gaze` if they are tracked.
fn headset(gaze: Option<[f32; 4]>) -> Poses {
    let posef = |[x, y, z, w]: [f32; 4]| xr::Posef {
        orientation: xr::Quaternionf { x, y, z, w },
        position: xr::Vector3f { x: 0.0, y: 1.6, z: 0.0 },
    };
    Poses {
        head: Some(posef([0.0, 0.0, 0.0, 1.0])),
        gaze: gaze.map(posef),
        ..Poses::default()
    }
}

/// `degrees` about the axis `axis` (0 up, 1 to the left).
fn turned(axis: usize, degrees: f32) -> [f32; 4] {
    let (s, c) = (degrees / 2.0).to_radians().sin_cos();
    let mut q = [0.0, 0.0, 0.0, c];
    q[axis] = s;
    q
}

/// Lids closed as far as each weight says (left, right), as XR_FB_face_tracking2 gives them.
fn lids(closed: [f32; 2]) -> Face {
    let mut weights = [0.0; 70];
    weights[F::EYES_CLOSED_L.into_raw() as usize] = closed[0];
    weights[F::EYES_CLOSED_R.into_raw() as usize] = closed[1];
    Face::Fb { weights, eyes: true }
}

fn close(got: &[f32], want: [f32; 5], what: &str) {
    let near = got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.02);
    assert!(near, "{what}: blink, up, down, left, right {got:?} for {want:?}");
}

/// A runtime whose player wears `package` and a headset.
fn in_headset(package: &Handle) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_headset(Vr::default());
    runtime.add_eyes();
    let e = runtime.spawn_package(package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime
}

/// Steps a player in a headset that stands still.
fn step(runtime: &mut Runtime, poses: Poses, dt: f32) {
    let mut input = runtime.world.resource_mut::<Input>();
    (input.forward, input.right) = (0.0, 0.0);
    runtime.world.insert_resource(HeadsetPoses(poses));
    runtime.step(dt);
}

#[test]
fn the_headsets_eye_tracking_replaces_the_players_automatic_eyes() {
    let mut runtime = in_headset(&plain());
    let mut run = |poses: Poses, seconds: f32| {
        let mut frames = Vec::new();
        for _ in 0..(seconds / DT) as u32 {
            step(&mut runtime, poses, DT);
            frames.push(seen(&runtime, 0).0);
        }
        frames
    };
    let blinks = |frames: &[Vec<f32>]| frames.iter().any(|w| w[0] != 0.0);
    assert!(
        blinks(&run(headset(None), PAUSE[1] + 1.0)),
        "blinks without eye tracking"
    );
    // 12 of the 30 degrees at which the shape is full.
    let tracked = run(headset(Some(turned(0, 12.0))), 2.0 * PAUSE[1]);
    assert!(!blinks(&tracked), "no blinks of its own while tracked");
    for w in &tracked[30..] {
        close(w, [0.0, 0.4, 0.0, 0.0, 0.0], "looks where the user does");
    }
    // The face tracker sees the lids: the less closed one counts, and the gaze behind them is the last one.
    let mut shut = headset(None);
    shut.face = Some(lids([0.7, 1.0]));
    close(&run(shut, 0.5)[20], [0.7, 0.4, 0.0, 0.0, 0.0], "closes its lids");
    run(headset(Some(turned(0, 12.0))), 0.5);
    let again = HOLD + PAUSE[0];
    let lost = run(headset(None), again - 0.1);
    assert!(!blinks(&lost), "a real blink loses the eyes for a moment");
    close(
        &lost[(HOLD / DT) as usize - 5],
        [0.0, 0.4, 0.0, 0.0, 0.0],
        "and the gaze stays meanwhile",
    );
    close(&lost[lost.len() - 1], [0.0; 5], "then it looks ahead by itself");
    assert!(blinks(&run(headset(None), PAUSE[1] + 1.0)), "blinks again");
}

#[test]
fn another_client_sees_the_users_own_eyes_while_they_are_tracked() {
    const WAIT: Duration = Duration::from_secs(20);
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let config = Config {
        listen: "127.0.0.1:0".parse().expect("address"),
        instances: vec![InstanceId(1)],
        max_players: 80,
        flight: false,
        ..Config::default()
    };
    let node = rt.block_on(async { Node::start(config) }).expect("node starts");
    let link = || {
        Link::connect(Connect {
            addr: node.addr,
            certificate: node.certificate.as_ref().to_vec(),
            place: InstanceId(1).into(),
        })
        .expect("network thread")
    };
    let package = plain();
    let mut user = in_headset(&package);
    user.add_network(link());
    (user.world.resource::<Network>()).set_avatar(package.content.expect("a named package"));
    // The other client's player shows no avatar, so nobody is there to look at.
    let mut other = Runtime::default();
    other.add_player();
    other.add_eyes();
    other.add_network(link());
    let mut library = Library::new(
        Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new()),
        None,
    );
    library.add(&package);
    other.add_remotes(library);

    // The user's client runs by the clock, as poses are stamped and played by it; the other's eyes several times as fast.
    const FAST: f32 = 1.0 / 30.0;
    let mut last = Instant::now();
    let mut frame = |poses: Poses| {
        std::thread::sleep(Duration::from_millis(5));
        step(&mut user, poses, last.elapsed().as_secs_f32());
        last = Instant::now();
        other.step(FAST);
        let shown = other.world.query::<&RemotePlayer>().iter(&other.world).next().copied();
        shown.filter(|r| r.avatar.is_some()).map(|_| seen(&other, 0).0)
    };
    // Steps until the other client shows the user's eyes as `want` says.
    let mut watch = |poses: Poses, want: &dyn Fn(&[f32]) -> bool, what: &str| {
        let start = Instant::now();
        let mut shown = None;
        while !shown.as_deref().is_some_and(want) {
            assert!(start.elapsed() < WAIT, "{what}: {shown:?}");
            shown = frame(poses);
        }
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.02;
    watch(headset(None), &|w| w[0] > 0.0, "blinks by itself");
    let left = headset(Some(turned(1, 12.0)));
    watch(left, &|w| near(w[3], 0.4), "looks to the left as the user does");
    // Frame after frame for longer than two pauses between blinks.
    let steady = Cell::new(2.0 * PAUSE[1]);
    let still = |w: &[f32]| {
        close(w, [0.0, 0.0, 0.0, 0.4, 0.0], "nothing by itself while tracked");
        steady.set(steady.get() - FAST);
        steady.get() <= 0.0
    };
    watch(left, &still, "nothing by itself while tracked");
    let mut shut = left;
    shut.face = Some(lids([1.0, 1.0]));
    watch(
        shut,
        &|w| near(w[0], 1.0) && near(w[3], 0.4),
        "closes the lids with the user",
    );
    watch(headset(None), &|w| w[0] == 0.0 && near(w[3], 0.0), "looks ahead again");
    watch(headset(None), &|w| w[0] > 0.0, "blinks by itself again");
}
