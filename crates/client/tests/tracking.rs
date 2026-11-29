//! Tracker input on the frame schedule (ADRs 0113, 0144): the scripted source's devices drive the player island's IK
//! targets through its avatar's offsets from the first frame, which calibrates its body trackers; other islands keep
//! none. The headset source (ADRs 0124, 0125, 0128) drives the head and hands from play-space poses, as the XR loop
//! sets them, with no calibration; body trackers calibrate on the button.

use civbb_anim::ik::{Goal, Targets};
use civbb_anim::tracking::{self, Calibration, Devices, Role};
use civbb_client::frame::Runtime;
use civbb_client::hands;
use civbb_client::package::Package;
use civbb_client::player::Player;
use civbb_client::tracking::{Scripted, Trackers, USER};
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::{Pose, conj, length, mul, scale, sub};
use civbb_format::Document;
use civbb_format::hierarchy::HumanBone;
use civbb_xr::{Poses, xr};

#[test]
fn scripted_trackers_calibrate_then_drive_the_players_targets() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_trackers(Scripted::new(10));
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.spawn_package(&package, 1, false, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    runtime.step(1.0 / 60.0);
    let trackers = runtime.world.resource::<Trackers>();
    let ratio = trackers.ratio(&package.avatar);
    assert!((ratio - 1.0 / USER).abs() < 1e-5, "{ratio}");
    let calibration = *trackers.calibrations.get(&package.id).expect("calibrated");
    // The first frame is the rest pose: every goal is its bone at rest.
    let rest = tracking::rest(&package.avatar).expect("a humanoid");
    let targets = runtime.islands()[0].targets;
    for (role, goal) in [
        (Role::Head, targets.head),
        (Role::LeftHand, targets.hands[0]),
        (Role::Hips, targets.hips),
        (Role::Chest, targets.chest),
        (Role::RightFoot, targets.feet[1]),
    ] {
        let (got, want) = (goal.expect("tracked"), rest[role as usize].expect("mapped"));
        assert!(length(sub(got.pos, want.pos)) < 1e-4, "{role:?} at {:?}", got.pos);
    }
    assert!(targets.elbows.iter().chain(&targets.knees).all(Option::is_some));
    assert_eq!(runtime.islands()[1].targets, Targets::default());
    // Later frames follow the devices.
    for _ in 0..30 {
        runtime.step(1.0 / 60.0);
    }
    let devices = runtime.world.resource::<Trackers>().devices;
    assert_eq!(runtime.islands()[0].targets, calibration.targets(&devices, ratio));
    assert_ne!(runtime.islands()[0].targets, targets);
}

fn posef(rot: [f32; 4], [x, y, z]: [f32; 3]) -> xr::Posef {
    let [qx, qy, qz, qw] = rot;
    xr::Posef {
        orientation: xr::Quaternionf {
            x: qx,
            y: qy,
            z: qz,
            w: qw,
        },
        position: xr::Vector3f { x, y, z },
    }
}

/// A play-space pose (OpenXR's, forward -Z) of a tracking-space device, the inverse of `from_play_space` at the
/// start.
fn play(device: Goal) -> xr::Posef {
    let [x, y, z] = device.pos;
    posef(mul([0.0, 1.0, 0.0, 0.0], device.rot), [-x, y, -z])
}

/// The grip of a controller held in a hand whose wrist is at `wrist`: the inverse of `hands::wrist`.
fn grip(wrist: xr::Posef, right: bool) -> xr::Posef {
    let q = |p: xr::Posef| [p.orientation.x, p.orientation.y, p.orientation.z, p.orientation.w];
    // The wrist's turn and offset from a grip at the origin, unturned.
    let turn = q(hands::wrist(&posef([0.0, 0.0, 0.0, 1.0], [0.0; 3]), right));
    let rot = mul(q(wrist), conj(turn));
    let off = hands::wrist(&posef(rot, [0.0; 3]), right).position;
    let p = wrist.position;
    posef(rot, [p.x - off.x, p.y - off.y, p.z - off.z])
}

/// The devices of a user [`USER`] times the avatar's size standing in its rest pose: the headset and wrists where
/// their fixed offsets have them, body trackers on their bones, unturned from them.
fn worn(avatar: &Document) -> Devices {
    let bones = tracking::rest(avatar).expect("a humanoid");
    let fixed = Calibration::new(avatar).wearing(&bones, 1.0 / USER);
    let mut out = bones.map(|b| {
        b.map(|g| Goal {
            pos: scale(g.pos, USER),
            ..g
        })
    });
    for role in [Role::Head, Role::LeftHand, Role::RightHand] {
        out[role as usize] = fixed[role as usize];
    }
    out
}

/// The headset's poses for `devices`: the head, and the hands as controllers' grips.
fn headset(devices: &Devices) -> Poses {
    let at = |role: Role| devices[role as usize].map(play);
    Poses {
        head: at(Role::Head),
        grips: [
            at(Role::LeftHand).map(|w| grip(w, false)),
            at(Role::RightHand).map(|w| grip(w, true)),
        ],
        ..Poses::default()
    }
}

#[test]
fn headset_poses_drive_the_head_and_hands_with_no_calibration() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_headset(Vr::default());
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    // A user 1.1 times the avatar's size in its rest pose, holding the controllers; calibrate is pressed, which
    // without body trackers does nothing.
    let mut poses = Poses {
        calibrate: true,
        ..headset(&worn(&package.avatar))
    };
    runtime.world.insert_resource(HeadsetPoses(poses));
    runtime.step(1.0 / 60.0);
    // The user's eye height is estimated from the head, so the room maps to the avatar at its size over theirs.
    let trackers = runtime.world.resource::<Trackers>();
    let ratio = trackers.ratio(&package.avatar);
    assert!((ratio - 1.0 / USER).abs() < 1e-5, "{ratio}");
    let calibration = trackers.calibrations[&package.id];
    assert!(calibration.offsets[Role::Hips as usize..].iter().all(Option::is_none));
    assert!(!trackers.calibrate);
    let close = |a: [f32; 3], b: [f32; 3]| length(sub(a, b)) < 1e-4;
    let bones = tracking::rest(&package.avatar).expect("a humanoid");
    let at_rest = runtime.islands()[0].targets;
    for (role, goal) in [
        (Role::Head, at_rest.head),
        (Role::LeftHand, at_rest.hands[0]),
        (Role::RightHand, at_rest.hands[1]),
    ] {
        let (got, want) = (goal.expect("tracked"), bones[role as usize].expect("mapped"));
        assert!(close(got.pos, want.pos), "{role:?} at {:?}", got.pos);
    }
    assert!(at_rest.hips.is_none() && at_rest.feet.iter().all(Option::is_none));

    // The user steps 10 cm right and 10 cm forward in the play space (+X, -Z): room scale (ADR 0125) moves the
    // avatar to its right (-X) and forward (+Z) by the ratio, so the head goal stays and the right hand, held still
    // in the room, is left behind. The left controller is lost: its hand gets no goal and keeps the animated pose.
    let head = poses.head.as_mut().expect("tracked");
    (head.position.x, head.position.z) = (head.position.x + 0.1, head.position.z - 0.1);
    (poses.grips[0], poses.calibrate) = (None, false);
    runtime.world.insert_resource(HeadsetPoses(poses));
    let before = runtime.world.resource::<Player>().pos;
    runtime.step(1.0 / 60.0);
    let moved = runtime.islands()[0].targets;
    let step = scale([-0.1, 0.0, 0.1], ratio);
    let went = sub(runtime.world.resource::<Player>().pos, before);
    assert!(close(went, step), "{went:?}");
    let want = at_rest.head.expect("tracked").pos;
    assert!(close(moved.head.expect("tracked").pos, want), "{:?}", moved.head);
    assert!(moved.hands[0].is_none());
    assert!(close(
        moved.hands[1].expect("tracked").pos,
        sub(at_rest.hands[1].expect("tracked").pos, step)
    ));
}

#[test]
fn body_trackers_from_the_headset_calibrate_then_reach_the_6_and_10_point_goals() {
    let package = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let humanoid = (package.avatar.avatar())
        .and_then(|a| a.humanoid.as_ref())
        .expect("a humanoid");
    let rest = tracking::rest(&package.avatar).expect("a humanoid");
    let devices = worn(&package.avatar);
    // XR_HTCX_vive_tracker_interaction's roles: waist, chest, feet, elbows, knees.
    use Role as R;
    let roles = [
        R::Hips,
        R::Chest,
        R::LeftFoot,
        R::RightFoot,
        R::LeftElbow,
        R::RightElbow,
        R::LeftKnee,
        R::RightKnee,
    ];
    for worn_roles in [&[R::Hips, R::LeftFoot, R::RightFoot][..], &roles] {
        let mut runtime = Runtime::default();
        runtime.add_player();
        runtime.add_headset(Vr::default());
        let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
        runtime.world.resource_mut::<Player>().island = Some(e);
        let mut poses = Poses {
            calibrate: true,
            ..headset(&devices)
        };
        for (pose, role) in poses.trackers.iter_mut().zip(roles) {
            *pose = worn_roles
                .contains(&role)
                .then(|| play(devices[role as usize].expect("mapped")));
        }
        runtime.world.insert_resource(HeadsetPoses(poses));
        runtime.step(1.0 / 60.0);
        let trackers = runtime.world.resource::<Trackers>();
        let calibration = *trackers.calibrations.get(&package.id).expect("calibrated");
        let ratio = trackers.ratio(&package.avatar);
        for role in roles {
            assert_eq!(
                calibration.offsets[role as usize].is_some(),
                worn_roles.contains(&role),
                "{role:?}"
            );
        }

        // The user lifts the left foot 10 cm and lowers the hips 5 cm: the IK puts the bones on the goals.
        poses.calibrate = false;
        poses.trackers[2].as_mut().expect("worn").position.y += 0.1;
        poses.trackers[0].as_mut().expect("worn").position.y -= 0.05;
        runtime.world.insert_resource(HeadsetPoses(poses));
        runtime.step(1.0 / 60.0);
        // TrackingType follows the calibration from the next frame on: 6 with hips and feet, more trackers or not.
        assert_eq!(runtime.world.resource::<Player>().vr, Some(6.0));
        let island = &runtime.islands()[0];
        let targets = island.targets;
        assert_eq!(
            targets,
            calibration.targets(&runtime.world.resource::<Trackers>().devices, ratio)
        );
        assert_eq!(targets.chest.is_some(), worn_roles.len() == 8);
        assert_eq!(targets.knees[0].is_some(), worn_roles.len() == 8);
        let lifted = targets.feet[0].expect("tracked").pos[1] - rest[Role::LeftFoot as usize].expect("mapped").pos[1];
        assert!((lifted - 0.1 / USER).abs() < 1e-4, "{lifted}");
        for (bone, goal) in [
            (HumanBone::Hips, targets.hips),
            (HumanBone::LeftFoot, targets.feet[0]),
            (HumanBone::RightFoot, targets.feet[1]),
        ] {
            let node = humanoid.node(bone).expect("mapped") as usize;
            let (got, want) = (
                island.world()[node].pos,
                island.origin.point(goal.expect("tracked").pos),
            );
            assert!(
                length(sub(got, want)) < 1e-3,
                "{} points: {bone:?} at {got:?}, goal {want:?}",
                worn_roles.len() + 3
            );
        }
    }
}
