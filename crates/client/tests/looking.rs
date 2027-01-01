//! At the desk one looks round while the body is held, and the eye goes where the posture has the head (ADR 0333).

use std::f32::consts::{FRAC_PI_2, TAU};

use civbb_client::controller::WorldMesh;
use civbb_client::extract::Camera;
use civbb_client::frame::Runtime;
use civbb_client::package::{Handle, Package};
use civbb_client::player::{FloorPose, Input, Player, View};
use civbb_client::station::Station;
use civbb_client::vr::Vr;
use civbb_core::math::{Pose, add, conj, length, mul, normalize, rotate, scale, sub};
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
pub(crate) fn sitter() -> Handle {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let hierarchy = avatar.hierarchy.clone();
    let humanoid = avatar
        .avatar_mut()
        .and_then(|a| a.humanoid.as_mut())
        .expect("a humanoid");
    humanoid.muscle_frames = civbb_anim::frames::derive(&hierarchy, humanoid);
    assert!(civbb_anim::defaults::apply(&mut avatar));
    let package = Package::new(avatar, Vec::new());
    // As whoever loads the player's own.
    package.model.leans();
    package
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
        pushed.world.resource_mut::<Input>().height = Some(0.5);
        still.world.resource_mut::<Input>().height = Some(0.5);
        for _ in 0..10 {
            input(&mut pushed, |i| i.look = [0.2, 0.0]);
            still.step(DT);
        }
        let p = player(&pushed);
        assert!(p.vr.is_some(), "in a headset");
        assert_eq!((p.aside, p.yaw), (0.0, player(&still).yaw), "{how:?}");
        assert_eq!(p.lean, [0.0; 3], "{how:?}");
        let stage = |r: &Runtime| r.world.resource::<Camera>().stage.expect("a play space");
        assert_eq!(stage(&pushed), stage(&still), "{how:?}");
    }
}

/// The postures in which the head is not where it stands.
#[derive(Clone, Copy, Debug)]
enum Low {
    Crouched,
    Prone,
    Held(Held),
}

const LOW: [Low; 5] = [
    Low::Crouched,
    Low::Prone,
    Low::Held(Held::Seat),
    Low::Held(Held::Floor(FloorPose::Sitting)),
    Low::Held(Held::Floor(FloorPose::Lying)),
];

/// Takes that posture up, and a second and a half to settle.
fn lower(runtime: &mut Runtime, how: Low) {
    match how {
        Low::Crouched => input(runtime, |i| i.crouch = true),
        Low::Prone => input(runtime, |i| i.prone = true),
        Low::Held(how) => held(runtime, how),
    }
    run(runtime, 1.5);
}

fn viewpoint(package: &Handle) -> Vec3 {
    package.avatar.avatar().expect("an avatar").viewpoint
}

/// The mean over 8 s, a whole period of a slow idle, of what `of` makes of the head in the avatar's space.
fn mean(runtime: &mut Runtime, head: usize, of: impl Fn(Pose) -> Vec3) -> Vec3 {
    let mut sum = [0.0; 3];
    for _ in 0..32 {
        run(runtime, 0.25);
        let mut at = bone(runtime, head);
        at.pos = sub(at.pos, player(runtime).pos);
        sum = add(sum, of(at));
    }
    scale(sum, 1.0 / 32.0)
}

#[test]
fn the_eye_rests_where_the_head_is() {
    let package = sitter();
    let (head, viewpoint) = (node(&package, HumanBone::Head), viewpoint(&package));
    let mut standing = world(&package, View::First);
    let on_head = mean(&mut standing, head, |h| rotate(conj(h.rot), sub(viewpoint, h.pos)));
    assert_eq!(player(&standing).lean, [0.0; 3]);
    for how in LOW {
        for view in [View::First, View::Third] {
            let mut runtime = world(&package, view);
            lower(&mut runtime, how);
            let camera = *runtime.world.resource::<Camera>();
            let eye = match view {
                View::First => camera.eye,
                _ => camera.target,
            };
            let eye = sub(eye, player(&runtime).pos);
            let there = mean(&mut runtime, head, |h| add(h.pos, rotate(h.rot, on_head)));
            assert!(
                length(sub(eye, there)) < 0.02,
                "{how:?}, {view:?}: {eye:?}, not {there:?}"
            );
            assert!(length(sub(eye, viewpoint)) > 0.05, "{how:?}: as standing");
        }
    }
}

#[test]
fn walking_does_not_bob() {
    let package = sitter();
    let head = node(&package, HumanBone::Head);
    for how in [Low::Crouched, Low::Prone] {
        let mut runtime = world(&package, View::First);
        lower(&mut runtime, how);
        let from = |r: &Runtime| sub(r.world.resource::<Camera>().eye, player(r).pos);
        let (was, mut low, mut high) = (from(&runtime), f32::MAX, f32::MIN);
        for _ in 0..120 {
            input(&mut runtime, |i| i.forward = 1.0);
            assert!(
                close(&from(&runtime), &was, 1e-4),
                "{how:?}: {:?} {was:?}",
                from(&runtime)
            );
            let y = bone(&runtime, head).pos[1];
            (low, high) = (low.min(y), high.max(y));
        }
        assert!(player(&runtime).pos[2] > 0.5, "{how:?}: it walks");
        assert!(high - low > 0.005, "{how:?}: the head moves by {}", high - low);
    }
}

#[test]
fn the_eye_glides() {
    let package = sitter();
    let mut runtime = world(&package, View::First);
    run(&mut runtime, 0.5);
    let eye = |r: &Runtime| r.world.resource::<Camera>().eye;
    let (standing, mut was) = (eye(&runtime), eye(&runtime));
    let mut passed = Vec::new();
    input(&mut runtime, |i| i.crouch = true);
    for _ in 0..90 {
        passed.push(eye(&runtime));
        runtime.step(DT);
    }
    let goal = eye(&runtime);
    let all = length(sub(goal, standing));
    assert!(all > 0.05, "{all}");
    for now in &passed {
        let most = length(sub(goal, was)) * (1.0 - (-DT / 0.07).exp());
        assert!(length(sub(*now, was)) <= most + 1e-3, "{now:?} after {was:?}");
        was = *now;
    }
    assert!(length(sub(passed[14], goal)) < 0.05 * all, "after 0.25 s");
}

#[test]
fn the_eye_stays_out_of_walls_and_floors() {
    let package = sitter();
    let lying = Low::Held(Held::Floor(FloorPose::Lying));
    let mut free = world(&package, View::First);
    lower(&mut free, lying);
    let eye = |r: &Runtime| r.world.resource::<Camera>().eye;
    assert!(eye(&free)[2] < -0.3, "it lies back: {:?}", eye(&free));
    // Behind the body, 5 cm from its capsule.
    let wall = -0.3;
    let mut runtime = world(&package, View::First);
    let document = crate::press::document(&[([0.0, 0.0, wall], 0)], &[2]);
    (runtime.world).insert_resource(WorldMesh::from_document(&document, Pose::IDENTITY));
    lower(&mut runtime, lying);
    let p = player(&runtime);
    assert!(length(p.pos) < 1e-3, "{:?}", p.pos);
    let at = eye(&runtime);
    assert!((at[2] - (wall + 0.1)).abs() < 0.01, "{at:?}");
    assert!(at[1] >= 0.05 * viewpoint(&package)[1] - 1e-4, "{at:?}");
}

#[test]
fn first_person_takes_a_view_from_behind_to_the_side() {
    let package = sitter();
    for side in [1.0, -1.0] {
        let mut runtime = world(&package, View::Third);
        held(&mut runtime, Held::Seat);
        input(&mut runtime, |i| i.look = [side * 2.5, 0.0]);
        assert_eq!(player(&runtime).aside, side * 2.5);
        runtime.world.resource_mut::<Player>().view = View::First;
        runtime.step(DT);
        assert_eq!(player(&runtime).aside, side * FRAC_PI_2);
        assert!(close(&seen(&runtime), &[side, 0.0, 0.0], 1e-4), "{:?}", seen(&runtime));
    }
}

#[test]
fn getting_up_leaves_the_eye_where_it_is() {
    let package = sitter();
    for (view, aside) in [(View::First, 1.5), (View::First, -1.5), (View::Third, 3.0)] {
        for pose in [FloorPose::Sitting, FloorPose::Lying] {
            let mut runtime = world(&package, view);
            held(&mut runtime, Held::Floor(pose));
            input(&mut runtime, |i| i.look = [aside, 0.0]);
            run(&mut runtime, 0.5);
            let eye = |r: &Runtime| player(r).eye(viewpoint(&package));
            let camera = |r: &Runtime| r.world.resource::<Camera>().eye;
            let (was, filmed) = (eye(&runtime), camera(&runtime));
            input(&mut runtime, |i| i.forward = 1.0);
            let p = player(&runtime);
            assert!(p.floor_pose.is_none() && p.aside == 0.0);
            // No further than the glide to the standing eye takes it in a frame.
            let standing = Player { lean: [0.0; 3], ..p }.eye(viewpoint(&package));
            let most = length(sub(standing, was)) * (1.0 - (-DT / 0.07).exp()) + 1e-3;
            for (now, was) in [(eye(&runtime), was), (camera(&runtime), filmed)] {
                let by = length(sub(now, was));
                assert!(by <= most, "{view:?}, {pose:?}: {by} m, not {most}");
            }
        }
    }
}

/// As a seat that goes away or is another's makes one: [`Player::stand`] where one looks.
#[test]
fn made_to_stand_up_the_eye_stays_where_it_is() {
    let package = sitter();
    for aside in [1.5, -1.5] {
        let mut runtime = world(&package, View::First);
        held(&mut runtime, Held::Seat);
        input(&mut runtime, |i| i.look = [aside, 0.0]);
        let mut p = player(&runtime);
        assert!(p.aside != 0.0 && length(p.lean) > 0.1);
        let (eye, heading) = (p.eye(viewpoint(&package)), p.heading());
        p.stand(p.pos, heading);
        assert!(p.station.is_none() && p.aside == 0.0);
        let by = length(sub(p.eye(viewpoint(&package)), eye));
        assert!(by < 1e-3, "{by} m");
    }
}

#[test]
fn no_frame_measures_and_the_eye_waits_for_it() {
    let package = Package::new(sitter().avatar.clone(), Vec::new());
    let mut runtime = world(&package, View::First);
    input(&mut runtime, |i| i.crouch = true);
    run(&mut runtime, 0.5);
    assert!(package.model.leans_known().is_none());
    assert_eq!(player(&runtime).lean, [0.0; 3]);
    let goal = package.model.leans().crouching;
    runtime.step(DT);
    let first = length(player(&runtime).lean);
    assert!(first > 0.0 && first < 0.5 * length(goal), "it glides: {first}");
    run(&mut runtime, 1.0);
    assert!(close(&player(&runtime).lean, &goal, 1e-3));
}
