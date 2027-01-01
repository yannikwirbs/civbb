//! The VR player on the frame schedule (ADR 0125), driven by simulated headset input: the left stick walks where the
//! head looks (or the left hand points), the right stick snap-turns 30° per push about the head, the head's room-scale
//! walk carries the capsule until a wall stops it while the view stays on the capsule, the head's height over the
//! user's sets the posture (ADR 0144: estimated rising only, or set; the avatar's size is the eye height setting), the platform values say VR, a seat holds the play space and the use button sits
//! and stands up, and the controllers' touches and pulls make the hands' gestures (ADR 0126). Comfort (ADR 0131):
//! seated mode lifts a seated user to standing height, one-handed mode moves, turns and runs on one stick, and the
//! vignette closes for stick motion only.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6, TAU};

use civbb_anim::tracking::{self, Role};
use civbb_client::comfort::Comfort;
use civbb_client::controller::{RADIUS, WorldMesh};
use civbb_client::extract::Camera;
use civbb_client::frame::{Runtime, Shows};
use civbb_client::gamepad::{SNAP, Turning};
use civbb_client::package::Package;
use civbb_client::player::{Input, Player, Posture, RUN, WALK, WorldRules};
use civbb_client::station::Station;
use civbb_client::tracking::Trackers;
use civbb_client::vr::{self, HeadsetPoses, Steer, Vr};
use civbb_core::math::{Pose, length, mul, rotate, sub};
use civbb_format::hierarchy::HumanBone;
use civbb_format::state::{Entry, Platform};
use civbb_xr::{Fingers, Poses, xr};

const DT: f32 = 1.0 / 60.0;
/// The user's eyes over the floor of the play space.
const EYES: f32 = 1.6;

fn close(a: [f32; 3], b: [f32; 3], within: f32) -> bool {
    length(sub(a, b)) < within
}

/// A play-space pose (floor at y 0, forward -Z) at `pos`, turned by `yaw` about +Y (positive to the left).
fn pose(pos: [f32; 3], yaw: f32) -> xr::Posef {
    let (s, c) = (yaw / 2.0).sin_cos();
    xr::Posef {
        orientation: xr::Quaternionf {
            x: 0.0,
            y: s,
            z: 0.0,
            w: c,
        },
        position: xr::Vector3f {
            x: pos[0],
            y: pos[1],
            z: pos[2],
        },
    }
}

/// A head at the play space's centre looking ahead, hands at its sides.
fn standing() -> Poses {
    Poses {
        head: Some(pose([0.0, EYES, 0.0], 0.0)),
        grips: [Some(pose([-0.7, 1.4, 0.0], 0.0)), Some(pose([0.7, 1.4, 0.0], 0.0))],
        ..Poses::default()
    }
}

/// The lean avatar as a VR player in `world`, with `Upright` declared on it: the runtime and the parameter's index.
fn vr_player(world: WorldMesh, vr: Vr) -> (Runtime, usize) {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let upright = avatar.state.entries.len();
    let entries = [
        Platform::Upright,
        Platform::VrMode,
        Platform::TrackingType,
        Platform::GestureLeft,
        Platform::GestureRight,
        Platform::GestureLeftWeight,
        Platform::GestureRightWeight,
    ];
    avatar
        .state
        .entries
        .extend(entries.map(|p| Entry::new(p.name(), p.kind(), 0.0)));
    let package = Package::new(avatar, Vec::new());
    let mut runtime = Runtime::default();
    runtime.world.insert_resource(world);
    runtime.add_player();
    runtime.add_headset(vr);
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    (runtime, upright)
}

/// One frame: the keys move nothing, as the viewer writes them each frame, and the headset is at `poses`.
fn frame(runtime: &mut Runtime, poses: Poses) {
    let mut input = runtime.world.resource_mut::<Input>();
    (input.forward, input.right) = (0.0, 0.0);
    runtime.world.insert_resource(HeadsetPoses(poses));
    runtime.step(DT);
}

/// Where the headset's eyes are in the world, as the render thread places them.
fn eye(runtime: &Runtime, poses: &Poses) -> [f32; 3] {
    let stage = runtime
        .world
        .resource::<Camera>()
        .stage
        .expect("the VR player places the stage");
    let p = poses.head.expect("tracked").position;
    stage.point([p.x, p.y, p.z])
}

/// The player's position after a second of the left stick fully forward.
fn walk(runtime: &mut Runtime, poses: Poses) -> [f32; 3] {
    // What a head that moved since the last frame carries the body is not the stick's.
    frame(runtime, poses);
    let start = runtime.world.resource::<Player>().pos;
    for _ in 0..60 {
        frame(
            runtime,
            Poses {
                sticks: [[0.0, 1.0], [0.0; 2]],
                ..poses
            },
        );
    }
    sub(runtime.world.resource::<Player>().pos, start)
}

#[test]
fn the_left_stick_walks_where_the_head_looks_or_the_hand_points() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    // Ahead: the avatar's forward, +Z.
    let went = walk(&mut runtime, standing());
    assert!(close(went, [0.0, 0.0, WALK], 1e-3), "{went:?}");
    // The head turned 30° left, short of turning the body: 30° left of the body, towards +X.
    let mut poses = standing();
    poses.head = Some(pose([0.0, EYES, 0.0], FRAC_PI_6));
    let went = walk(&mut runtime, poses);
    let (s, c) = FRAC_PI_6.sin_cos();
    assert!(close(went, [WALK * s, 0.0, WALK * c], 1e-3), "{went:?}");
    // Only the slow turn after a head that stays turned: less than what is past SETTLED.
    let yaw = runtime.world.resource::<Player>().yaw;
    assert!(yaw > 0.0 && yaw < FRAC_PI_6 - vr::SETTLED, "{yaw}");
    // Steering by the hand: the left controller points 30° right while the head looks ahead.
    runtime.world.resource_mut::<Vr>().steer = Steer::Hand;
    let mut poses = standing();
    poses.aims[0] = Some(pose([-0.2, 1.2, -0.3], -FRAC_PI_6));
    let went = walk(&mut runtime, poses);
    assert!(close(went, [-WALK * s, 0.0, WALK * c], 1e-3), "{went:?}");
}

#[test]
fn the_body_turns_after_the_head_past_45_degrees_and_the_room_stays() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    frame(&mut runtime, standing());
    let mut poses = standing();
    poses.head = Some(pose([0.0, EYES, 0.0], FRAC_PI_2));
    let before = eye(&runtime, &poses);
    frame(&mut runtime, poses);
    let yaw = runtime.world.resource::<Player>().yaw;
    // At once to 45 degrees of the head, and the first frame of the slow turn after it.
    let want = FRAC_PI_4 + slowly(FRAC_PI_4);
    assert!((yaw - want).abs() < 1e-4, "{yaw} {want}");
    // The same head pose is seen from the same place: the play space turned back by what the body turned.
    assert!(close(eye(&runtime, &poses), before, 1e-4));
}

/// What one frame of the slow turn takes of a head `off` radians from the body.
fn slowly(off: f32) -> f32 {
    (off - vr::SETTLED) * (1.0 - (-DT / vr::SETTLE).exp())
}

/// The lean avatar's head bone and viewpoint, avatar space.
fn head_and_eyes(runtime: &Runtime) -> ([f32; 3], [f32; 3]) {
    let island = runtime.world.resource::<Player>().island.expect("a player");
    let avatar = &runtime.world.get::<Shows>(island).expect("shown").0.avatar;
    let head = tracking::rest(avatar).expect("a humanoid")[Role::Head as usize].expect("a head");
    (head.pos, avatar.avatar().expect("an avatar").viewpoint)
}

/// How far the eyes are ahead of the head's bone, which is what the capsule is under.
fn eyes_ahead(runtime: &Runtime) -> f32 {
    let (head, eyes) = head_and_eyes(runtime);
    eyes[2] - head[2]
}

#[test]
fn turning_or_nodding_the_head_moves_no_body() {
    let mut vr = Vr::default();
    vr.height = Some(EYES);
    let (mut runtime, _) = vr_player(WorldMesh::plane(), vr);
    frame(&mut runtime, standing());
    let start = runtime.world.resource::<Player>().pos;
    // The head bone in the play space (+Z behind), by the headset looking ahead.
    let (head, eyes) = head_and_eyes(&runtime);
    let ratio = eyes[1] / EYES;
    let arm = [0.0, (head[1] - eyes[1]) / ratio, (eyes[2] - head[2]) / ratio];
    let neck = [arm[0], EYES + arm[1], arm[2]];
    let about_neck = |axis: usize, degrees: f32, neck: [f32; 3]| {
        let (s, c) = (degrees.to_radians() / 2.0).sin_cos();
        let mut q = [0.0, 0.0, 0.0, c];
        q[axis] = s;
        let mut head = pose(sub(neck, rotate(q, arm)), 0.0);
        head.orientation = xr::Quaternionf {
            x: q[0],
            y: q[1],
            z: q[2],
            w: q[3],
        };
        Poses {
            head: Some(head),
            ..standing()
        }
    };
    for (axis, degrees) in [(1, 30.0), (1, -30.0), (0, 40.0), (0, -60.0), (2, 25.0), (1, 0.0)] {
        frame(&mut runtime, about_neck(axis, degrees, neck));
        let pos = runtime.world.resource::<Player>().pos;
        assert!(
            close(pos, start, 1e-3),
            "axis {axis}, {degrees}: {pos:?} from {start:?}"
        );
    }
    // A step still moves it.
    frame(&mut runtime, about_neck(1, 0.0, [neck[0], neck[1], neck[2] - 0.1]));
    let went = sub(runtime.world.resource::<Player>().pos, start);
    assert!(close(went, [0.0, 0.0, 0.1 * ratio], 1e-3), "{went:?}");
}

#[test]
fn the_body_turns_after_a_head_that_stays_turned() {
    for (degrees, least, most) in [(30.0_f32, 14.0, 15.0), (-30.0, -15.0, -14.0), (10.0, 0.0, 0.0)] {
        let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
        frame(&mut runtime, standing());
        let stage = runtime.world.resource::<Camera>().stage.expect("placed");
        let mut poses = standing();
        poses.head = Some(pose([0.0, EYES, 0.0], degrees.to_radians()));
        for _ in 0..600 {
            frame(&mut runtime, poses);
        }
        let mut yaw = runtime.world.resource::<Player>().yaw.to_degrees();
        if yaw > 180.0 {
            yaw -= 360.0;
        }
        assert!(yaw >= least && yaw <= most, "{yaw} after {degrees}");
        let now = runtime.world.resource::<Camera>().stage.expect("placed");
        assert!(close(now.pos, stage.pos, 1e-3), "{:?} {:?}", now.pos, stage.pos);
        let ahead = |p: Pose| rotate(p.rot, [0.0, 0.0, -1.0]);
        assert!(close(ahead(now), ahead(stage), 1e-4));
    }
}

#[test]
fn snap_turns_step_30_degrees_per_push_about_the_head() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::new(Turning::Snap(SNAP), Steer::Head));
    // The user stands 0.4 m off the play space's centre: room scale puts the avatar under the head first.
    let mut poses = standing();
    poses.head = Some(pose([0.4, EYES, 0.0], 0.0));
    frame(&mut runtime, poses);
    let at = eye(&runtime, &poses);
    let push = Poses {
        sticks: [[0.0; 2], [1.0, 0.0]],
        ..poses
    };
    for _ in 0..10 {
        frame(&mut runtime, push);
    }
    let yaw = runtime.world.resource::<Player>().yaw;
    assert!((yaw - (TAU - SNAP)).abs() < 1e-4, "one step right while held: {yaw}");
    // The view turned about the head's bone, which is over the capsule: the eyes, ahead of it, swing with the body.
    let lead = eyes_ahead(&runtime);
    let swung = [at[0] - lead * SNAP.sin(), at[1], at[2] - lead * (1.0 - SNAP.cos())];
    assert!(close(eye(&runtime, &poses), swung, 1e-4));
    let stage = runtime.world.resource::<Camera>().stage.expect("placed");
    let ahead = rotate(stage.rot, [0.0, 0.0, -1.0]);
    assert!(close(ahead, [-SNAP.sin(), 0.0, SNAP.cos()], 1e-4), "{ahead:?}");
    frame(&mut runtime, poses);
    frame(&mut runtime, push);
    let yaw = runtime.world.resource::<Player>().yaw;
    assert!(
        (yaw - (TAU - 2.0 * SNAP)).abs() < 1e-4,
        "a second push, a second step: {yaw}"
    );
}

#[test]
fn the_head_walks_into_a_wall_and_stops_with_the_view_on_the_capsule() {
    // A wall across +Z, 1 m ahead of the avatar.
    let mut world = WorldMesh::plane();
    let (a, b, c, d) = ([-5.0, 0.0, 1.0], [5.0, 0.0, 1.0], [5.0, 3.0, 1.0], [-5.0, 3.0, 1.0]);
    world.add([[a, b, c], [a, c, d]]);
    let (mut runtime, _) = vr_player(world, Vr::default());
    // The capsule is under the head bone; the eyes are ahead of it as the avatar's viewpoint is.
    let ahead = eyes_ahead(&runtime);
    // The user walks 2 m forward in the room (-Z in the play space), 1 cm a frame.
    let mut poses = standing();
    let mut nearest = f32::MAX;
    for i in 0..=200 {
        poses.head = Some(pose([0.0, EYES, -0.01 * i as f32], 0.0));
        frame(&mut runtime, poses);
        let (eye, pos) = (eye(&runtime, &poses), runtime.world.resource::<Player>().pos);
        assert!(
            close([eye[0], 0.0, eye[2] - ahead], pos, 1e-4),
            "frame {i}: the eye {eye:?} over the capsule {pos:?}"
        );
        nearest = nearest.min(1.0 - eye[2]);
    }
    let pos = runtime.world.resource::<Player>().pos;
    assert!((pos[2] - (1.0 - RADIUS)).abs() < 0.02, "stopped at the wall: {pos:?}");
    assert!(
        nearest > RADIUS - ahead - 0.02,
        "the view never passed the wall: {nearest}"
    );
}

#[test]
fn the_heads_height_over_the_users_sets_the_posture_and_the_platform_values_say_vr() {
    let (mut runtime, upright) = vr_player(WorldMesh::plane(), Vr::default());
    let params = |runtime: &mut Runtime| {
        (runtime.island_mut(0).animator_mut().expect("an animator").params[upright..upright + 3]).to_vec()
    };
    frame(&mut runtime, standing());
    // No calibration: standing, VR, head and hands.
    assert_eq!(params(&mut runtime), [1.0, 1.0, 3.0]);
    assert!(runtime.islands()[0].hide_head);
    // The head at half the user's standing height: crouching; a fifth: prone.
    for (height, posture) in [
        (0.5, Posture::Crouching),
        (0.2, Posture::Prone),
        (1.0, Posture::Standing),
    ] {
        let mut poses = standing();
        poses.head = Some(pose([0.0, EYES * height, 0.0], 0.0));
        frame(&mut runtime, poses);
        assert_eq!(runtime.world.resource::<Player>().posture, posture);
        let upright_value = params(&mut runtime)[0];
        assert!((upright_value - height).abs() < 1e-4, "{upright_value}");
    }
    assert_eq!(runtime.world.resource::<Input>().height, Some(1.0));
}

#[test]
fn a_seat_holds_the_play_space_while_the_head_moves_freely() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    let seat = Station {
        seat: [0.5, 0.0, 0.5],
        yaw: FRAC_PI_2,
        exit: [0.5, 0.0, 1.5],
        seated: true,
    };
    runtime.world.spawn(seat);
    frame(&mut runtime, standing());
    runtime.world.resource_mut::<Input>().interact = true;
    frame(&mut runtime, standing());
    assert_eq!(runtime.world.resource::<Player>().pos, seat.seat);
    let at = eye(&runtime, &standing());
    // Leaning 20 cm to the right: the seat stays, the view moves 20 cm in avatar metres (the room maps at the
    // avatar's eye height over the user's) to the avatar's right (+Z, facing +X).
    let mut poses = standing();
    poses.head = Some(pose([0.2, EYES, 0.0], 0.0));
    frame(&mut runtime, poses);
    assert_eq!(runtime.world.resource::<Player>().pos, seat.seat);
    let moved = sub(eye(&runtime, &poses), at);
    let ratio = at[1] / EYES;
    assert!(close(moved, [0.0, 0.0, 0.2 * ratio], 1e-4), "{moved:?}");
}

/// Somebody who stands in the room is on the seat all the same, looking ahead (#399).
#[test]
fn a_seat_brings_the_headset_down_to_it_and_getting_up_gives_the_height_back() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    let hierarchy = avatar.hierarchy.clone();
    let humanoid = avatar
        .avatar_mut()
        .and_then(|a| a.humanoid.as_mut())
        .expect("a humanoid");
    humanoid.muscle_frames = civbb_anim::frames::derive(&hierarchy, humanoid);
    assert!(civbb_anim::defaults::apply(&mut avatar));
    let package = Package::new(avatar, Vec::new());
    let mut runtime = Runtime::default();
    runtime.world.insert_resource(WorldMesh::plane());
    runtime.add_player();
    runtime.add_headset(Vr::default());
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    let seat = Station {
        seat: [0.5, 0.5, 0.5],
        yaw: FRAC_PI_2,
        exit: [0.5, 0.0, 1.5],
        seated: true,
    };
    runtime.world.spawn(seat);
    // Looking 30 degrees to the left as they sit down.
    let poses = Poses {
        head: Some(pose([0.0, EYES, 0.0], FRAC_PI_6)),
        ..standing()
    };
    let press = Poses {
        interact: true,
        ..poses
    };
    frame(&mut runtime, poses);
    let stood = eye(&runtime, &poses)[1];
    frame(&mut runtime, press);
    let (player, island) = (runtime.world.resource::<Player>(), runtime.islands()[0]);
    let sitting = island.model().sitting().expect("fitted");
    let [x, y, z] = sub(eye(&runtime, &poses), player.pos);
    assert!(
        (y - (stood + sitting.head[1])).abs() < 1e-3,
        "{y} of {stood}, {sitting:?}"
    );
    assert!(sitting.head[1] < -0.2, "{sitting:?}");
    // The seat looks along +X.
    let viewpoint = package.avatar.avatar().expect("an avatar").viewpoint;
    let ahead = [viewpoint[2] + sitting.head[2], -viewpoint[0] - sitting.head[0]];
    assert!(
        (x - ahead[0]).abs() < 1e-3 && (z - ahead[1]).abs() < 1e-3,
        "{x} {z}, {ahead:?}"
    );
    // The body sits: nothing pulls its hips off the sit pose, and the height is still that of somebody standing.
    for _ in 0..60 {
        frame(&mut runtime, poses);
    }
    let humanoid = package.avatar.avatar().and_then(|a| a.humanoid.as_ref());
    let hips = humanoid.and_then(|h| h.node(HumanBone::Hips)).expect("mapped");
    let hips = runtime.islands()[0].world()[hips as usize];
    assert!((hips.pos[1] - seat.seat[1]).abs() < 0.15, "{hips:?}");
    assert_eq!(runtime.world.resource::<Player>().posture, Posture::Standing);
    // Seated mode set on the seat: still on it.
    runtime.world.resource_mut::<Vr>().seated = true;
    for _ in 0..2 {
        frame(&mut runtime, poses);
    }
    let on = eye(&runtime, &poses)[1] - runtime.world.resource::<Player>().pos[1];
    assert!((on - (stood + sitting.head[1])).abs() < 1e-3, "{on}");
    runtime.world.resource_mut::<Vr>().seated = false;
    frame(&mut runtime, poses);
    frame(&mut runtime, press);
    assert!(runtime.world.resource::<Player>().station.is_none());
    let up = eye(&runtime, &poses)[1];
    assert!((up - stood).abs() < 1e-3, "{up} {stood}");
}

#[test]
fn the_use_button_sits_down_and_stands_up() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    let seat = Station {
        seat: [0.5, 0.0, 0.5],
        yaw: FRAC_PI_2,
        exit: [0.5, 0.0, 1.5],
        seated: true,
    };
    runtime.world.spawn(seat);
    let press = Poses {
        interact: true,
        ..standing()
    };
    frame(&mut runtime, standing());
    frame(&mut runtime, press);
    assert_eq!(runtime.world.resource::<Player>().pos, seat.seat);
    frame(&mut runtime, standing());
    frame(&mut runtime, press);
    let player = runtime.world.resource::<Player>();
    assert!(player.station.is_none());
    assert!(close(player.pos, seat.exit, 1e-4), "{:?}", player.pos);
}

#[test]
fn touches_and_pulls_make_the_legacy_gestures_and_the_trigger_their_weight() {
    let (mut runtime, upright) = vr_player(WorldMesh::plane(), Vr::default());
    let fingers = |thumb, trigger_touch, trigger, squeeze| Fingers {
        trigger,
        trigger_touch,
        squeeze,
        thumb,
    };
    // Thumb resting, index on the trigger, trigger pull, grip; the gesture and its weight.
    let table: [(Fingers, u8, f32); 9] = [
        (fingers(true, true, 1.0, 1.0), 1, 1.0),
        (fingers(true, true, 0.0, 1.0), 1, 0.0),
        (fingers(true, false, 0.6, 1.0), 1, 0.6),
        (fingers(false, false, 0.0, 0.0), 2, 0.0),
        (fingers(true, false, 0.0, 1.0), 3, 0.0),
        (fingers(true, false, 0.0, 0.4), 0, 0.0),
        (fingers(false, false, 0.0, 0.5), 6, 0.0),
        (fingers(false, true, 0.3, 0.9), 7, 0.3),
        (fingers(true, true, 0.2, 0.0), 0, 0.2),
    ];
    for (f, gesture, weight) in table {
        let poses = Poses {
            fingers: [Some(f), None],
            ..standing()
        };
        frame(&mut runtime, poses);
        let got = runtime.island_mut(0).animator_mut().expect("an animator").params[upright + 3..upright + 7].to_vec();
        assert_eq!(got, [f32::from(gesture), 0.0, weight, 0.0], "{f:?}");
    }
    // Peace and rock'n'roll need fingers apart, which hand tracking gives (#169), not a grip.
    assert_eq!(vr::gesture([true, false, false, true, true]), 4);
    assert_eq!(vr::gesture([false, false, true, true, false]), 5);
}

#[test]
fn seated_mode_lifts_a_seated_user_to_their_standing_height() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    frame(&mut runtime, standing());
    let tall = eye(&runtime, &standing());
    // Sitting down: the head 0.6 m lower is a crouch.
    let mut sitting = standing();
    sitting.head = Some(pose([0.0, EYES - 0.6, 0.0], 0.0));
    frame(&mut runtime, sitting);
    assert_eq!(runtime.world.resource::<Player>().posture, Posture::Crouching);
    let low = eye(&runtime, &sitting);
    // Seated mode stands the avatar up and puts the eyes where they were standing.
    runtime.world.resource_mut::<Vr>().seated = true;
    frame(&mut runtime, sitting);
    assert_eq!(runtime.world.resource::<Player>().posture, Posture::Standing);
    assert_eq!(runtime.world.resource::<Input>().height, Some(1.0));
    assert!(close(eye(&runtime, &sitting), tall, 1e-4));
    // The lift is measured once: leaning down 0.2 m lowers the eyes by as much, in avatar metres.
    let mut leaning = standing();
    leaning.head = Some(pose([0.0, EYES - 0.8, 0.0], 0.0));
    frame(&mut runtime, leaning);
    let ratio = tall[1] / EYES;
    assert!(close(sub(tall, eye(&runtime, &leaning)), [0.0, 0.2 * ratio, 0.0], 1e-3));
    // Off again: back down.
    runtime.world.resource_mut::<Vr>().seated = false;
    frame(&mut runtime, sitting);
    assert!(close(eye(&runtime, &sitting), low, 1e-4));
}

#[test]
fn one_handed_the_one_stick_walks_turns_and_runs() {
    let mut vr = Vr::new(Turning::Snap(SNAP), Steer::Head);
    vr.one_handed = Some(1);
    let (mut runtime, _) = vr_player(WorldMesh::plane(), vr);
    // The right stick half forward walks at half speed; the left stick does nothing.
    let half = Poses {
        sticks: [[1.0, 1.0], [0.0, 0.5]],
        ..standing()
    };
    // The first frame puts the body under the head.
    frame(&mut runtime, standing());
    let start = runtime.world.resource::<Player>().pos;
    for _ in 0..60 {
        frame(&mut runtime, half);
    }
    let went = sub(runtime.world.resource::<Player>().pos, start);
    assert!(close(went, [0.0, 0.0, WALK / 2.0], 1e-3), "{went:?}");
    // Sideways it snaps once per push.
    for _ in 0..10 {
        frame(
            &mut runtime,
            Poses {
                sticks: [[0.0; 2], [1.0, 0.0]],
                ..standing()
            },
        );
    }
    let yaw = runtime.world.resource::<Player>().yaw;
    assert!((yaw - (TAU - SNAP)).abs() < 1e-4, "{yaw}");
    // Pushed all the way it runs, along the new facing.
    frame(&mut runtime, standing());
    let start = runtime.world.resource::<Player>().pos;
    for _ in 0..60 {
        frame(
            &mut runtime,
            Poses {
                sticks: [[0.0; 2], [0.0, 1.0]],
                ..standing()
            },
        );
    }
    let went = length(sub(runtime.world.resource::<Player>().pos, start));
    assert!((went - RUN).abs() < 1e-2, "{went}");
}

#[test]
fn the_vignette_closes_for_stick_motion_but_not_for_room_scale_or_snaps() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::new(Turning::Snap(SNAP), Steer::Head));
    runtime.world.resource_mut::<Comfort>().vignette = 1.0;
    let amount = |runtime: &Runtime| runtime.world.resource::<Comfort>().amount;
    frame(&mut runtime, standing());
    // Walking 1 m across the room at 2 m/s, and snap turns.
    for i in 1..=30 {
        let mut poses = standing();
        poses.head = Some(pose([i as f32 / 30.0, EYES, 0.0], 0.0));
        poses.sticks[1] = [if i % 2 == 0 { 1.0 } else { 0.0 }, 0.0];
        frame(&mut runtime, poses);
        assert!(amount(&runtime) < 1e-4, "frame {i}: {}", amount(&runtime));
    }
    // The stick walks: the vignette closes at 4 per second, all the way in a quarter second.
    let stick = Poses {
        sticks: [[0.0, 1.0], [0.0; 2]],
        ..standing()
    };
    frame(&mut runtime, stick);
    assert!((amount(&runtime) - 4.0 * DT).abs() < 1e-4, "{}", amount(&runtime));
    for _ in 0..15 {
        frame(&mut runtime, stick);
    }
    assert!((amount(&runtime) - 1.0).abs() < 1e-3, "{}", amount(&runtime));
    for _ in 0..16 {
        frame(&mut runtime, standing());
    }
    assert!(amount(&runtime) < 1e-4, "open again: {}", amount(&runtime));
}

#[test]
fn the_users_height_is_estimated_rising_only_or_set_and_the_avatars_size_is_the_eye_height() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    let height = |runtime: &Runtime| runtime.world.resource::<Trackers>().height.expect("known");
    let at = |y: f32| Poses {
        head: Some(pose([0.0, y, 0.0], 0.0)),
        ..standing()
    };
    // Started sitting: the first head height. Standing up, the estimate rises over seconds, not at once, and
    // crouching does not lower it.
    frame(&mut runtime, at(1.2));
    assert_eq!(height(&runtime), 1.2);
    frame(&mut runtime, at(EYES));
    assert!(
        height(&runtime) > 1.2 && height(&runtime) < 1.21,
        "{}",
        height(&runtime)
    );
    for _ in 0..600 {
        frame(&mut runtime, at(EYES));
    }
    assert!((height(&runtime) - EYES).abs() < 0.01, "{}", height(&runtime));
    frame(&mut runtime, at(0.8));
    assert!((height(&runtime) - EYES).abs() < 0.01);
    // The user's setting wins: a head at that height has the eyes at the avatar's own eye height.
    runtime.world.resource_mut::<Vr>().height = Some(1.75);
    frame(&mut runtime, at(1.75));
    assert_eq!(height(&runtime), 1.75);
    let eyes = eye(&runtime, &at(1.75))[1];
    let viewpoint = {
        let player = runtime.world.resource::<Player>();
        let island = player.island.expect("a player");
        let shows = runtime.world.get::<Shows>(island).expect("shown");
        shows.0.avatar.avatar().expect("an avatar").viewpoint[1]
    };
    assert!((eyes - viewpoint).abs() < 1e-4, "{eyes} {viewpoint}");
    // The avatar's size is the player's eye height: a standing user sees from it.
    runtime.world.resource_mut::<Player>().eye_height = Some(3.1);
    frame(&mut runtime, at(1.75));
    assert!((eye(&runtime, &at(1.75))[1] - 3.1).abs() < 1e-4);
}

#[test]
fn one_handed_the_other_stick_alone_neither_walks_nor_turns() {
    for hand in [0, 1] {
        let mut vr = Vr::new(Turning::Snap(SNAP), Steer::Head);
        vr.one_handed = Some(hand);
        let (mut runtime, _) = vr_player(WorldMesh::plane(), vr);
        frame(&mut runtime, standing());
        let (start, yaw) = (
            runtime.world.resource::<Player>().pos,
            runtime.world.resource::<Player>().yaw,
        );
        let mut sticks = [[0.0; 2]; 2];
        sticks[1 - hand] = [1.0, 1.0];
        for _ in 0..60 {
            frame(&mut runtime, Poses { sticks, ..standing() });
        }
        let player = runtime.world.resource::<Player>();
        assert!(close(player.pos, start, 1e-5), "hand {hand}: {:?}", player.pos);
        assert_eq!(player.yaw, yaw, "hand {hand}");
    }
}

#[test]
fn flying_the_stick_follows_the_heads_pitch_and_walking_stays_level() {
    // The head looking 30 degrees up, the stick fully forward for a second.
    let up = FRAC_PI_6;
    let mut poses = standing();
    poses.head = Some(xr::Posef {
        orientation: xr::Quaternionf {
            x: (up / 2.0).sin(),
            y: 0.0,
            z: 0.0,
            w: (up / 2.0).cos(),
        },
        ..pose([0.0, EYES, 0.0], 0.0)
    });
    // Walking: level.
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    frame(&mut runtime, poses);
    let went = walk(&mut runtime, poses);
    assert!(went[1].abs() < 1e-4 && went[2] > 0.0, "{went:?}");
    // Flying: up and ahead along the look.
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    runtime.world.resource_mut::<WorldRules>().flight = true;
    runtime.world.resource_mut::<Player>().flying = true;
    frame(&mut runtime, poses);
    let went = walk(&mut runtime, poses);
    let climb = went[1].atan2(went[0].hypot(went[2]));
    assert!(went[1] > 0.5 && (climb - up).abs() < 0.02, "{went:?}");
}

/// A head at the play space's centre, looking `up` degrees up and turned a quarter to the left first, tilted by `roll`
/// degrees.
fn looking(up: f32, roll: f32) -> Poses {
    let turn = |axis: usize, degrees: f32| {
        let (s, c) = (degrees.to_radians() / 2.0).sin_cos();
        let mut q = [0.0, 0.0, 0.0, c];
        q[axis] = s;
        q
    };
    let [x, y, z, w] = mul(mul(turn(1, 90.0), turn(0, up)), turn(2, roll));
    let mut head = pose([0.0, EYES, 0.0], 0.0);
    head.orientation = xr::Quaternionf { x, y, z, w };
    Poses {
        head: Some(head),
        ..Poses::default()
    }
}

/// Lying down, bending down far or looking behind oneself over the head turns nobody round (#248), and the stick still
/// walks ahead. The head faces a quarter to the left, and the body has turned after it.
#[test]
fn looking_past_straight_up_or_down_does_not_turn_the_body() {
    for roll in [0.0, 10.0] {
        for sign in [1.0, -1.0] {
            let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
            let yaw = |runtime: &Runtime| runtime.world.resource::<Player>().yaw;
            // Turned after the head, which stays where it is.
            for _ in 0..600 {
                frame(&mut runtime, looking(0.0, 0.0));
            }
            let settled = yaw(&runtime);
            for up in 0..=135 {
                frame(&mut runtime, looking(sign * up as f32, roll));
                let off = (yaw(&runtime) - settled).abs().to_degrees();
                assert!(
                    off < 1.0 + 2.0 * roll,
                    "{off} degrees off at {up} up, sign {sign}, roll {roll}"
                );
            }
            // The head's noise around the vertical.
            let before = yaw(&runtime);
            for i in 0..90 {
                let noise = if i % 2 == 0 { 0.1 } else { -0.1 };
                frame(&mut runtime, looking(sign * (90.0 + noise), roll + noise));
            }
            assert!((yaw(&runtime) - before).abs() < 0.1, "{before} {}", yaw(&runtime));
        }
    }
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    let went = walk(&mut runtime, looking(-110.0, 0.0));
    assert!(went[0] > 0.9 * WALK && went[2].abs() < 0.1, "{went:?}");
    // Lying on the side, the look is level and says it all, whichever side of upright the noise puts the head on.
    for roll in [89.0, 91.0, -89.0, -91.0] {
        let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
        frame(&mut runtime, looking(0.0, roll));
        let yaw = runtime.world.resource::<Player>().yaw;
        let want = FRAC_PI_4 + slowly(FRAC_PI_4);
        assert!((yaw - want).abs() < 1e-3, "{yaw} at {roll}");
    }
}

/// "My height" pressed in seated mode by someone who sits: the view stays at the avatar's eyes (#248).
#[test]
fn setting_the_height_in_seated_mode_keeps_the_eyes() {
    let (mut runtime, _) = vr_player(WorldMesh::plane(), Vr::default());
    frame(&mut runtime, standing());
    let tall = eye(&runtime, &standing());
    let mut sitting = standing();
    sitting.head = Some(pose([0.0, EYES - 0.5, 0.0], 0.0));
    runtime.world.resource_mut::<Vr>().seated = true;
    frame(&mut runtime, sitting);
    for height in [EYES - 0.5, EYES] {
        // As the menu's button does.
        runtime.world.resource_mut::<Vr>().height = Some(height);
        frame(&mut runtime, sitting);
        // Over the floor the view may move by a little: the room scales about the body, which the eyes are ahead of.
        let now = eye(&runtime, &sitting);
        assert!(
            (now[1] - tall[1]).abs() < 1e-4 && close(now, tall, eyes_ahead(&runtime)),
            "{now:?} {tall:?}"
        );
    }
}
