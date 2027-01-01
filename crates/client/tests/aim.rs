//! What a hand's ray means in a headset: also what it passes closely, for a moment (ADR 0331).

use civbb_client::frame::Runtime;
use civbb_client::grabs::Grabs;
use civbb_client::package::Package;
use civbb_client::player::{Player, View};
use civbb_client::scripts::Scripts;
use civbb_client::toys::shape::TALL;
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::{Pose, add, conj, length, rotate, sub};
use civbb_format::Document;
use civbb_format::math::Vec3;
use civbb_script_host::Limits;
use civbb_xr::{Fingers, Poses, xr};

use crate::hands_touch::hanging;
use crate::pickups::{at, board, holds, lone, player, scripted, vr, watching};
use crate::press::{button, counting, document, got, module, posef, put, rings, runtime, settle};

const DT: f32 = 0.1;

/// The headset at the origin of the play space, the hand `h` at `x` of it, 1.2 m before a wall at z 1.5 and turned by
/// `yaw` degrees to the play space's left (the world's +x is its right).
fn pose(runtime: &mut Runtime, h: usize, x: f32, yaw: f32, trigger: f32) {
    let mut poses = Poses {
        head: Some(posef([0.0, 1.6, 0.0])),
        ..Poses::default()
    };
    let half = (yaw.to_radians() * 0.5).sin_cos();
    poses.aims[h] = Some(xr::Posef {
        orientation: xr::Quaternionf {
            x: 0.0,
            y: half.0,
            z: 0.0,
            w: half.1,
        },
        ..posef([x, 1.2, -0.3])
    });
    poses.fingers[h] = Some(Fingers {
        trigger,
        ..Fingers::default()
    });
    runtime.world.insert_resource(HeadsetPoses(poses));
}

/// [`pose`], held for a second.
fn hold_at(runtime: &mut Runtime, h: usize, x: f32, trigger: f32) {
    pose(runtime, h, x, 0.0, trigger);
    settle(runtime);
}

#[test]
fn a_hand_that_points_a_little_beside_a_button_means_it() {
    let mut runtime = button("");
    runtime.add_headset(Vr::default());
    let mut presses = 0.0;
    for h in 0..2 {
        for x in [-1.1, 1.1] {
            hold_at(&mut runtime, h, x, 0.0);
            assert_eq!(rings(&runtime).len(), 1, "hand {h} at {x}");
            hold_at(&mut runtime, h, x, 1.0);
            presses += 1.0;
            assert_eq!(got(&runtime), [presses, 3.0], "hand {h} at {x}");
        }
        for x in [-1.35, 1.35] {
            hold_at(&mut runtime, h, x, 0.0);
            assert_eq!(rings(&runtime), [] as [Vec3; 0], "hand {h} at {x}");
            hold_at(&mut runtime, h, x, 1.0);
            assert_eq!(got(&runtime), [presses, 3.0], "hand {h} at {x}");
        }
    }
}

#[test]
fn what_hides_a_button_hides_it_from_a_ray_beside_it() {
    for hidden in [false, true] {
        // The second wall is on the hand's side of the world, and its edge 1.05 from the middle.
        let mut nodes = vec![([0.0, 0.0, 1.5], 0)];
        let mut walls = vec![2];
        if hidden {
            nodes.push(([-0.05, 0.0, 0.9], 0));
            walls.push(3);
        }
        let mut runtime = runtime(document(&nodes, &walls), counting(&[3], ""), Limits::default());
        runtime.add_headset(Vr::default());
        hold_at(&mut runtime, 1, 1.08, 0.0);
        assert_eq!(rings(&runtime).len(), usize::from(!hidden), "{hidden}");
        hold_at(&mut runtime, 1, 1.08, 1.0);
        assert_eq!(got(&runtime)[0], if hidden { 0.0 } else { 1.0 }, "{hidden}");
    }
}

#[test]
fn a_target_just_lost_stays_meant_for_a_moment() {
    for (steps, presses) in [(1, 1.0), (5, 0.0)] {
        let mut runtime = button("");
        runtime.add_headset(Vr::default());
        hold_at(&mut runtime, 1, 0.9, 0.0);
        assert_eq!(rings(&runtime).len(), 1);
        pose(&mut runtime, 1, 0.9, -40.0, 0.0);
        for _ in 1..steps {
            runtime.step(DT);
        }
        pose(&mut runtime, 1, 0.9, -40.0, 1.0);
        runtime.step(DT);
        assert_eq!(rings(&runtime).len(), usize::from(steps == 1), "{steps}");
        settle(&mut runtime);
        assert_eq!(got(&runtime)[0], presses, "{steps}");
        assert_eq!(rings(&runtime), [] as [Vec3; 0], "{steps}");
    }
}

#[test]
fn what_the_ray_meets_wins_at_once() {
    // Two buttons with 0.4 m between them.
    let nodes = [([1.2, 0.0, 1.5], 0), ([-1.2, 0.0, 1.5], 0)];
    let mut runtime = runtime(document(&nodes, &[2, 3]), counting(&[3, 4], ""), Limits::default());
    runtime.add_headset(Vr::default());
    // The play space's +x is the world's -x: the second button.
    hold_at(&mut runtime, 1, -0.5, 0.0);
    pose(&mut runtime, 1, 0.5, 0.0, 1.0);
    runtime.step(DT);
    settle(&mut runtime);
    assert_eq!(got(&runtime), [1.0, 4.0]);

    // A pickup on the ray, and a button 5 degrees beside it.
    let mut document = document(&[([0.0, 1.4, 1.5], 0), ([0.0, 1.4, 1.5], 0)], &[]);
    board(&mut document, 2, [-0.05, -0.6], [0.05, 0.6]);
    board(&mut document, 3, [-0.5, -0.6], [-0.108, 0.6]);
    scripted(&mut document, &[2], Vec::new());
    // Logs each event's number only: the button has no pickup's properties to read.
    let wasm = module(
        &["log"],
        r#"(func (export "wants") (param $o i32) (result i32) (i32.eq (local.get $o) (i32.const 4)))
           (func (export "event") (param $e i32) (param i32)
             i32.const 0 local.get $e i32.const 48 i32.add i32.store16 i32.const 0 i32.const 1 call $log)
           (func (export "update"))"#,
    );
    let mut runtime = player(document, wasm, Limits::default());
    runtime.add_headset(Vr::default());
    let grips = [[-0.25, 1.4, -0.35], [0.0, 1.4, -0.35]];
    vr(&mut runtime, grips, [false; 2], 0.0);
    assert_eq!(rings(&runtime).len(), 1);
    vr(&mut runtime, grips, [false; 2], 1.0);
    assert!(runtime.world.resource::<Scripts>().lines().is_empty());
}

#[test]
fn a_fist_a_little_beside_a_pickup_takes_it_by_its_edge() {
    // The board's place seen from the wrist that took it, the ray through its middle or 5 degrees beside it.
    let taken = [0.0, 0.208].map(|x| {
        let mut runtime = player(lone(), watching(""), Limits::default());
        runtime.add_headset(Vr::default());
        let grips = [[-0.25, 1.4, -0.35], [x, 1.4, -0.35]];
        vr(&mut runtime, grips, [false; 2], 0.0);
        vr(&mut runtime, grips, [false, true], 0.0);
        assert_eq!(holds(&runtime, 1), Some(2), "{x}");
        let wrist = runtime.islands()[1].wrist(1);
        rotate(conj(wrist.rot), sub(at(&runtime, 2), wrist.pos))
    });
    let apart = length(sub(taken[0], taken[1]));
    assert!((apart - 0.1).abs() < 0.01, "{taken:?}");
}

#[test]
fn at_a_desk_only_what_the_eyes_meet_is_meant() {
    let mut runtime = button("");
    runtime.world.resource_mut::<Player>().view = View::First;
    // The wall's edge is 33.7 degrees beside the look from the origin.
    for yaw in [37.7_f32, -37.7] {
        put(&mut runtime, [0.0; 3], yaw.to_radians());
        assert_eq!(rings(&runtime), [] as [Vec3; 0], "{yaw}");
        runtime.world.resource_mut::<civbb_client::player::Input>().interact = true;
        settle(&mut runtime);
        assert_eq!(got(&runtime), [0.0, 0.0], "{yaw}");
    }
}

/// Another's hanging chain, beside the right palm.
fn chain_at_the_right_palm(runtime: &mut Runtime) {
    let wrist = runtime.islands()[1].wrist(1).pos;
    let mut other = hanging(Vec::new());
    other.avatar_mut().expect("an avatar").viewpoint = [0.0, TALL, 0.0];
    let pos = [wrist[0], wrist[1] - 0.8, wrist[2] + 0.06];
    let at = Pose { pos, ..Pose::IDENTITY };
    runtime.spawn_package(&Package::new(other, Vec::new()), (1 << 32) | 5, false, at);
}

#[test]
fn a_hand_at_hair_grabs_it_and_no_pickup_beside_its_ray() {
    let mut runtime = player(lone(), watching(""), Limits::default());
    runtime.add_headset(Vr::default());
    let grips = [[-0.25, 1.4, -0.35], [0.208, 1.4, -0.35]];
    vr(&mut runtime, grips, [false; 2], 0.0);
    // The right hand's alone: the left one's ray passes the board too.
    let both = rings(&runtime).len();
    chain_at_the_right_palm(&mut runtime);
    vr(&mut runtime, grips, [false; 2], 0.0);
    assert_eq!((both, rings(&runtime).len()), (1, 1), "the left hand's");
    vr(&mut runtime, grips, [false, true], 0.0);
    assert!(runtime.world.resource::<Grabs>().holds(1));
    assert_eq!(holds(&runtime, 1), None);
}

#[test]
fn a_button_sunk_into_a_wall_is_meant_from_the_side_and_one_behind_it_is_not() {
    // A button of 10 cm, half in a wall at z 1.5 or wholly behind it.
    for (z, seen) in [(1.5, true), (1.6, false)] {
        let mut document = document(&[([0.0, 1.2, z], 0), ([0.0, 0.0, 1.5], 0)], &[3]);
        cube(&mut document, 2, 0.05);
        let mut runtime = runtime(document, counting(&[3], ""), Limits::default());
        runtime.add_headset(Vr::default());
        let mut presses = 0.0;
        for side in [-1.0, 1.0] {
            // A metre to the side of it, the ray 4 degrees further out than its front edge.
            let (x, ahead): (f32, f32) = (side, 1.45 - 0.3);
            let yaw = x.signum() * (((x.abs() - 0.05) / ahead).atan().to_degrees() - 4.0);
            pose(&mut runtime, 1, x, yaw, 0.0);
            settle(&mut runtime);
            assert_eq!(rings(&runtime).len(), usize::from(seen), "{z} {side}");
            pose(&mut runtime, 1, x, yaw, 1.0);
            settle(&mut runtime);
            presses += f32::from(u8::from(seen));
            assert_eq!(got(&runtime)[0], presses, "{z} {side}");
        }
    }
}

#[test]
fn a_sunken_button_that_is_turned_and_stretched_is_meant_from_the_side() {
    let (y, w) = 15.0_f32.to_radians().sin_cos();
    let size = [1.0, 0.5, 1.5];
    for (z, seen) in [(1.5, true), (1.7, false)] {
        let mut document = document(&[([0.0, 1.2, z], 0), ([0.0, 0.0, 1.5], 0)], &[3]);
        cube(&mut document, 2, 0.05);
        let rest = &mut document.hierarchy.nodes[2].rest;
        (rest.rotation, rest.scale) = ([0.0, y, 0.0, w], size);
        // Its upright edges, seen from above.
        let edges = [[-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]].map(|[a, b]: [f32; 2]| {
            let edge = [0.05 * a * size[0], 0.0, 0.05 * b * size[2]];
            add(rotate([0.0, y, 0.0, w], edge), [0.0, 0.0, z])
        });
        let mut runtime = runtime(document, counting(&[3], ""), Limits::default());
        runtime.add_headset(Vr::default());
        let mut presses = 0.0;
        for side in [-1.0, 1.0] {
            // A metre to the side of it, the ray a degree further out than all its edges: from one side the
            // outermost is inside the wall. The play space's +x is the world's -x.
            let off = edges
                .iter()
                .map(|e| ((1.0 + side * e[0]) / (e[2] - 0.3)).atan().to_degrees())
                .fold(f32::INFINITY, f32::min);
            let yaw = side * (off - 1.0);
            pose(&mut runtime, 1, side, yaw, 0.0);
            settle(&mut runtime);
            assert_eq!(rings(&runtime).len(), usize::from(seen), "{z} {side}");
            pose(&mut runtime, 1, side, yaw, 1.0);
            settle(&mut runtime);
            presses += f32::from(u8::from(seen));
            assert_eq!(got(&runtime)[0], presses, "{z} {side}");
        }
    }
}

#[test]
fn hidden_buttons_nearer_the_ray_leave_the_one_in_sight_meant() {
    // The ray meets a wall close to its edge. Two buttons are behind the wall and one is beyond the edge, further off the ray.
    let nodes = [
        ([0.1, 1.2, 1.7], 0),
        ([0.1, 1.32, 1.7], 0),
        ([-0.15, 1.2, 1.5], 0),
        ([1.02, 0.0, 1.5], 0),
        ([-1.02, 0.0, 1.5], 0),
    ];
    for shut in [false, true] {
        // With a wall on the other side of the edge too, only the slit of 4 cm between them is open.
        let walls: &[u32] = if shut { &[5, 6] } else { &[5] };
        let mut nodes = nodes;
        nodes[2].0[2] = if shut { 1.7 } else { 1.5 };
        let mut document = document(&nodes, walls);
        for node in 2..5 {
            cube(&mut document, node, 0.05);
        }
        let mut runtime = runtime(document, counting(&[3, 4, 5], ""), Limits::default());
        runtime.add_headset(Vr::default());
        // Towards the hidden ones.
        pose(&mut runtime, 1, 0.0, 1.5, 0.0);
        settle(&mut runtime);
        assert_eq!(rings(&runtime).len(), usize::from(!shut), "{shut}");
        pose(&mut runtime, 1, 0.0, 1.5, 1.0);
        settle(&mut runtime);
        assert_eq!(got(&runtime), if shut { [0.0; 2] } else { [1.0, 5.0] }, "{shut}");
    }
}

/// A cube with sides of twice `half` around `node`.
fn cube(document: &mut Document, node: u32, half: f32) {
    let mut mesh = document.meshes[0].clone();
    mesh.node = node;
    let corner = |c: usize| std::array::from_fn(|k| if c >> k & 1 == 0 { -half } else { half });
    mesh.positions = (0..8).map(corner).collect();
    let sides = [
        [0, 1, 3, 2],
        [4, 6, 7, 5],
        [0, 4, 5, 1],
        [2, 3, 7, 6],
        [0, 2, 6, 4],
        [1, 5, 7, 3],
    ];
    mesh.indices = sides.iter().flat_map(|&[a, b, c, d]| [a, b, c, a, c, d]).collect();
    document.meshes.push(mesh);
}

#[test]
fn a_fist_takes_a_pickup_just_lost_and_not_one_long_lost() {
    for (steps, taken) in [(1, Some(2)), (5, None)] {
        let mut runtime = player(lone(), watching(""), Limits::default());
        runtime.add_headset(Vr::default());
        let grips = [[-0.25, 1.4, -0.35], [0.0, 1.4, -0.35]];
        vr(&mut runtime, grips, [false; 2], 0.0);
        // The right ray turned 40 degrees to the side, off the board.
        let mut poses = runtime.world.resource::<HeadsetPoses>().0;
        let (y, w) = (-20.0_f32).to_radians().sin_cos();
        let orientation = xr::Quaternionf { x: 0.0, y, z: 0.0, w };
        poses.aims[1] = Some(xr::Posef {
            orientation,
            ..posef(grips[1])
        });
        runtime.world.insert_resource(HeadsetPoses(poses));
        for _ in 1..steps {
            runtime.step(DT);
        }
        poses.fingers[1] = Some(Fingers {
            squeeze: 1.0,
            ..Fingers::default()
        });
        runtime.world.insert_resource(HeadsetPoses(poses));
        runtime.step(DT);
        settle(&mut runtime);
        assert_eq!(holds(&runtime, 1), taken, "{steps}");
    }
}

#[test]
fn a_hand_at_hair_takes_the_pickup_its_ray_meets() {
    let mut runtime = player(lone(), watching(""), Limits::default());
    runtime.add_headset(Vr::default());
    let grips = [[-0.25, 1.4, -0.35], [0.0, 1.4, -0.35]];
    vr(&mut runtime, grips, [false; 2], 0.0);
    chain_at_the_right_palm(&mut runtime);
    vr(&mut runtime, grips, [false; 2], 0.0);
    vr(&mut runtime, grips, [false, true], 0.0);
    assert_eq!(holds(&runtime, 1), Some(2));
    assert!(!runtime.world.resource::<Grabs>().holds(1));
}
