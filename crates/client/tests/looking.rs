//! At the desk one looks round while the body is held, and the eye goes where the posture has the head (ADR 0333).

use std::f32::consts::{FRAC_PI_2, TAU};

use civbb_client::extract::Camera;
use civbb_client::frame::Runtime;
use civbb_client::package::{Handle, Package};
use civbb_client::player::{FloorPose, Input, Player, View};
use civbb_client::station::Station;
use civbb_client::vr::Vr;
use civbb_core::math::{Pose, mul, normalize, sub};
use civbb_format::hierarchy::HumanBone;
use civbb_format::math::{Quat, Vec3};

const DT: f32 = 1.0 / 60.0;

/// The ways a body is held still.
#[derive(Clone, Copy, Debug)]
enum Held {
    Seat,
    Floor(FloorPose),
}

const HELD: [Held; 3] = [
    Held::Seat,
    Held::Floor(FloorPose::Sitting),
    Held::Floor(FloorPose::Lying),
];

/// A generated humanoid with the built-in locomotion, and so its seat and floor poses.
fn sitter() -> Handle {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let hierarchy = avatar.hierarchy.clone();
    let humanoid = avatar
        .avatar_mut()
        .and_then(|a| a.humanoid.as_mut())
        .expect("a humanoid");
    humanoid.muscle_frames = civbb_anim::frames::derive(&hierarchy, humanoid);
    assert!(civbb_anim::defaults::apply(&mut avatar));
    Package::new(avatar, Vec::new())
}

fn node(package: &Handle, bone: HumanBone) -> usize {
    (package.avatar.avatar().and_then(|a| a.humanoid.as_ref()))
        .and_then(|h| h.node(bone))
        .expect("the bone") as usize
}

/// The player, in `view`, as that avatar on the floor at the origin; a seat a metre ahead.
fn world(package: &Handle, view: View) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.world.spawn(Station {
        seat: [0.0, 0.45, 1.0],
        yaw: 0.0,
        exit: [0.0, 0.0, 1.5],
        seated: true,
    });
    let e = runtime.spawn_package(package, 0, true, Pose::IDENTITY);
    let mut player = runtime.world.resource_mut::<Player>();
    (player.island, player.view) = (Some(e), view);
    runtime
}

fn input(runtime: &mut Runtime, set: impl FnOnce(&mut Input)) {
    set(&mut runtime.world.resource_mut::<Input>());
    runtime.step(DT);
}

fn run(runtime: &mut Runtime, seconds: f32) {
    for _ in 0..(seconds / DT).round() as u32 {
        runtime.step(DT);
    }
}

fn player(runtime: &Runtime) -> Player {
    *runtime.world.resource::<Player>()
}

fn held(runtime: &mut Runtime, how: Held) {
    match how {
        Held::Seat => input(runtime, |i| i.interact = true),
        Held::Floor(pose) => {
            input(runtime, |i| i.pose = true);
            if pose == FloorPose::Lying {
                input(runtime, |i| i.pose = true);
            }
        }
    }
    let p = player(runtime);
    match how {
        Held::Seat => assert!(p.station.is_some()),
        Held::Floor(pose) => assert_eq!(p.floor_pose, Some(pose)),
    }
    run(runtime, 1.0);
}

fn bone(runtime: &Runtime, node: usize) -> Pose {
    runtime.islands()[0].world()[node]
}

/// The camera's direction.
fn seen(runtime: &Runtime) -> Vec3 {
    let camera = runtime.world.resource::<Camera>();
    normalize(sub(camera.target, camera.eye))
}

/// The angle between two rotations.
fn between(a: Quat, b: Quat) -> f32 {
    let d: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
    2.0 * d.abs().min(1.0).acos()
}

fn close(a: &[f32], b: &[f32], within: f32) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= within)
}

#[test]
fn a_seated_player_looks_aside() {
    let package = sitter();
    let head = node(&package, HumanBone::Head);
    let legs = [
        HumanBone::Hips,
        HumanBone::LeftUpperLeg,
        HumanBone::LeftFoot,
        HumanBone::RightFoot,
    ]
    .map(|b| node(&package, b));
    for how in HELD {
        // Two of the same, one of which looks aside.
        let [mut turned, mut still] = [(); 2].map(|()| world(&package, View::First));
        held(&mut turned, how);
        held(&mut still, how);
        input(&mut turned, |i| i.look = [0.5, 0.0]);
        still.step(DT);
        let p = player(&turned);
        assert_eq!((p.aside, p.yaw, p.turn), (0.5, 0.0, 0.0), "{how:?}");
        let want = [0.5_f32.sin(), 0.0, 0.5_f32.cos()];
        assert!(close(&seen(&turned), &want, 1e-4), "{how:?}: {:?}", seen(&turned));
        for n in legs {
            assert!(close(&bone(&turned, n).pos, &bone(&still, n).pos, 1e-4), "{how:?}: {n}");
        }
        let about_y = [0.0, 0.25_f32.sin(), 0.0, 0.25_f32.cos()];
        let wanted = mul(about_y, bone(&still, head).rot);
        let got = bone(&turned, head).rot;
        assert!(between(got, wanted) < 1e-3, "{how:?}: {got:?} {wanted:?}");
        input(&mut turned, |i| i.look = [3.0, 0.0]);
        assert_eq!(player(&turned).aside, FRAC_PI_2, "{how:?}");
    }
    // Third person goes all the way round, and the head never flips.
    let mut runtime = world(&package, View::Third);
    held(&mut runtime, Held::Seat);
    let (mut was, mut round) = (bone(&runtime, head).rot, 0.0);
    for _ in 0..70 {
        let before = player(&runtime).aside;
        input(&mut runtime, |i| i.look = [0.1, 0.0]);
        round += (player(&runtime).aside - before).rem_euclid(TAU);
        let now = bone(&runtime, head).rot;
        assert!(between(was, now) <= 0.11, "at {}", player(&runtime).aside);
        was = now;
    }
    assert!((round - 7.0).abs() < 1e-3, "{round}");
}

#[test]
fn getting_up_keeps_the_view() {
    let package = sitter();
    for how in HELD {
        for view in [View::First, View::Third] {
            let mut runtime = world(&package, view);
            held(&mut runtime, how);
            input(&mut runtime, |i| i.look = [0.8, 0.2]);
            let was = seen(&runtime);
            input(&mut runtime, |i| match how {
                Held::Seat => i.jump = true,
                Held::Floor(_) => i.forward = 1.0,
            });
            let p = player(&runtime);
            assert!(p.station.is_none() && p.floor_pose.is_none(), "{how:?}");
            assert_eq!(p.aside, 0.0, "{how:?}");
            assert!((p.yaw - 0.8).abs() < 1e-5, "{how:?}: {}", p.yaw);
            assert!(
                close(&seen(&runtime), &was, 1e-5),
                "{how:?}: {:?} {was:?}",
                seen(&runtime)
            );
        }
    }
}

#[test]
fn a_headset_keeps_its_view() {
    let package = sitter();
    for how in HELD {
        // Two of the same, one of which pushes the stick while the body is held.
        let [mut pushed, mut still] = [(); 2].map(|()| {
            let mut runtime = world(&package, View::First);
            runtime.add_headset(Vr::default());
            runtime
        });
        held(&mut pushed, how);
        held(&mut still, how);
        for _ in 0..10 {
            input(&mut pushed, |i| i.look = [0.2, 0.0]);
            still.step(DT);
        }
        let p = player(&pushed);
        assert!(p.vr.is_some(), "in a headset");
        assert_eq!((p.aside, p.yaw), (0.0, player(&still).yaw), "{how:?}");
        let stage = |r: &Runtime| r.world.resource::<Camera>().stage.expect("a play space");
        assert_eq!(stage(&pushed), stage(&still), "{how:?}");
    }
}
