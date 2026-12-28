//! What a world's scripts see of players and do to the local one (ADR 0299).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

use civbb_client::Island;
use civbb_client::frame::Runtime;
use civbb_client::net::names::Ask;
use civbb_client::net::{Network, Status};
use civbb_client::package::Handle;
use civbb_client::player::{Input, Player};
use civbb_client::vr::Haptics;
use civbb_core::math::{Pose, mul, rotate};
use civbb_format::hierarchy::HumanBone;
use civbb_format::math::{Quat, Vec3};
use civbb_script_host::Limits;
use civbb_xr::Pulse;

use crate::remote::{lean, node as server, online};
use crate::scripts::{close, module, node, point, runtime, scripted, scripts, until, world_of};

const DT: f32 = 0.05;

/// A world with `nodes` objects at its origin, handles 2 and up, moved by `wasm`.
fn world(nodes: usize, wasm: Vec<u8>) -> Handle {
    world_of(vec![node([0.0; 3], 0); nodes], wasm, Limits::default())
}

/// Gives `runtime`'s player the lean avatar.
fn dress(runtime: &mut Runtime) {
    let island = runtime.spawn_package(&lean(), 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(island);
}

/// What the module set node `i` to, as it wrote it: our x is its -x.
fn read(runtime: &Runtime, i: usize) -> Vec3 {
    let [x, y, z] = point(runtime, i, [0.0; 3]);
    [-x, y, z]
}

/// Where node `i` points its own x, y or z.
fn axis(runtime: &Runtime, i: usize, axis: Vec3) -> Vec3 {
    let [x, y, z] = point(runtime, i, axis);
    let origin = point(runtime, i, [0.0; 3]);
    [x - origin[0], y - origin[1], z - origin[2]]
}

/// `$at handle place` and `$turn handle place`: puts an object where a place of the first player is, turned as it is.
const PLACES: &str = r#"
  (func $at (param $h i32) (param $n i32) (local $x f32) (local $y f32) (local $z f32)
    (call $player_point (call $player_at (i32.const 0)) (local.get $n))
    local.set $z local.set $y local.set $x
    (call $set_local_position (local.get $h) (local.get $x) (local.get $y) (local.get $z)))
  (func $turn (param $h i32) (param $n i32) (local $x f32) (local $y f32) (local $z f32) (local $w f32)
    (call $player_turn (call $player_at (i32.const 0)) (local.get $n))
    local.set $w local.set $z local.set $y local.set $x
    (call $set_local_rotation (local.get $h) (local.get $x) (local.get $y) (local.get $z) (local.get $w)))
"#;

/// Object 2: how many are there, the first one's number, and its flags local, master and VR as bits. Object 3: the
/// length of its name.
const WHO: &str = r#"(local $p i32)
    (local.set $p (call $player_at (i32.const 0)))
    (call $set_local_position (i32.const 2)
      (f32.convert_i32_s (call $player_count))
      (f32.convert_i32_s (local.get $p))
      (f32.add (call $player_number (local.get $p) (i32.const 1))
        (f32.add (f32.mul (f32.const 2) (call $player_number (local.get $p) (i32.const 2)))
                 (f32.mul (f32.const 4) (call $player_number (local.get $p) (i32.const 3))))))
    (call $set_local_position (i32.const 3)
      (f32.convert_i32_s (call $player_name_length (local.get $p))) (f32.const 0) (f32.const 0))"#;

const WHO_IMPORTS: [&str; 6] = [
    "player_count",
    "player_at",
    "player_number",
    "player_name_length",
    "set_local_position",
    "set_local_rotation",
];

#[test]
fn alone_the_player_is_number_one_local_and_master() {
    let wasm = module(&WHO_IMPORTS, &format!(r#"(func (export "update") {WHO})"#));
    let mut runtime = runtime(&world(2, wasm));
    until(&mut runtime, DT, |r| close(read(r, 1), [1.0, 1.0, 3.0]));
    assert!(close(read(&runtime, 2), ["Player 1".len() as f32, 0.0, 0.0]));
}

#[test]
fn places_of_the_local_player_are_where_it_stands() {
    let imports = [
        "player_at",
        "player_point",
        "player_turn",
        "set_local_position",
        "set_local_rotation",
    ];
    let update = r#"(func (export "update") (local $x f32) (local $y f32) (local $z f32) (local $w f32)
        (call $at (i32.const 2) (i32.const 0)) (call $turn (i32.const 2) (i32.const 0))
        (call $at (i32.const 3) (i32.const 1)) (call $turn (i32.const 3) (i32.const 1))
        (call $at (i32.const 4) (i32.const 2)) (call $at (i32.const 5) (i32.const 3))
        (call $at (i32.const 6) (i32.const 4)) (call $at (i32.const 7) (i32.const 26))
        (call $player_turn (call $player_at (i32.const 0)) (i32.const 0))
        local.set $w local.set $z local.set $y local.set $x
        (call $set_local_position (i32.const 8) (local.get $y) (local.get $w) (f32.const 0)))"#;
    let wasm = module(&imports, &format!("{PLACES}{update}"));
    let mut runtime = runtime(&world(7, wasm));
    dress(&mut runtime);
    let (yaw, pitch) = (1.0f32, 0.5f32);
    let mut player = runtime.world.resource_mut::<Player>();
    (player.pos, player.yaw, player.pitch) = ([1.0, 0.0, 2.0], yaw, pitch);
    let entity = player.island.expect("dressed");
    until(&mut runtime, DT, |r| close(read(r, 1), [-1.0, 0.0, 2.0]));
    for _ in 0..20 {
        runtime.step(DT);
        std::thread::sleep(Duration::from_millis(2));
    }

    let island = runtime.world.get::<Island>(entity).expect("the island");
    let package = lean();
    let humanoid = package
        .avatar
        .avatar()
        .and_then(|a| a.humanoid.as_ref())
        .expect("a humanoid");
    let head = island.place(humanoid.node(HumanBone::Head).expect("a head"), [0.0; 3]);
    let expected = [
        [1.0, 0.0, 2.0],
        island.eye_point().expect("eyes"),
        island.wrist(0).pos,
        island.wrist(1).pos,
        [1.0, 0.0, 2.0],
        head,
    ];
    for (i, at) in expected.into_iter().enumerate() {
        assert!(
            close(point(&runtime, i + 1, [0.0; 3]), at),
            "node {i}: {:?} {at:?}",
            point(&runtime, i + 1, [0.0; 3])
        );
    }
    assert!(expected[1][1] > 1.0, "the head is above the feet: {expected:?}");
    // Turned as the player, then as it looks: up by the pitch.
    let around: Quat = [0.0, (yaw / 2.0).sin(), 0.0, (yaw / 2.0).cos()];
    let up: Quat = [(-pitch / 2.0).sin(), 0.0, 0.0, (-pitch / 2.0).cos()];
    for (i, turn) in [(1, around), (2, mul(around, up))] {
        for a in [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0]] {
            assert!(
                close(axis(&runtime, i, a), rotate(turn, a)),
                "node {i}: {:?}",
                axis(&runtime, i, a)
            );
        }
    }
    // Unity turns the other way about +Y.
    assert!(
        close(read(&runtime, 7), [-(yaw / 2.0).sin(), (yaw / 2.0).cos(), 0.0]),
        "{:?}",
        read(&runtime, 7)
    );
}

#[test]
fn speeds_a_script_sets_move_the_player() {
    let wasm = module(
        &["player_at", "set_player_number"],
        r#"(func (export "update") (local $p i32)
             (local.set $p (call $player_at (i32.const 0)))
             (call $set_player_number (local.get $p) (i32.const 4) (f32.const 5))
             (call $set_player_number (local.get $p) (i32.const 5) (f32.const 1000))
             (call $set_player_number (local.get $p) (i32.const 6) (f32.const 3))
             (call $set_player_number (local.get $p) (i32.const 7) (f32.const 50))
             (call $set_player_number (local.get $p) (i32.const 8) (f32.const 2))
             (call $set_player_number (local.get $p) (i32.const 4) (f32.const nan)))"#,
    );
    let mut runtime = runtime(&world(0, wasm));
    until(&mut runtime, DT, |r| r.world.resource::<Player>().speeds.walk == 5.0);
    let speeds = runtime.world.resource::<Player>().speeds;
    assert_eq!((speeds.run, speeds.strafe, speeds.gravity), (20.0, 3.0, 2.0));

    let mut over = |forward: f32, right: f32, run: bool| {
        runtime.world.resource_mut::<Player>().pos = [0.0; 3];
        let mut input = runtime.world.resource_mut::<Input>();
        (input.forward, input.right, input.run) = (forward, right, run);
        runtime.step(DT);
        let [x, _, z] = runtime.world.resource::<Player>().pos;
        x.hypot(z) / DT
    };
    for (got, speed) in [
        (over(1.0, 0.0, false), 5.0),
        (over(1.0, 0.0, true), 20.0),
        (over(0.0, 1.0, false), 3.0),
    ] {
        assert!((got - speed).abs() < 1e-2, "{got} {speed}");
    }

    *runtime.world.resource_mut::<Input>() = Input {
        jump: true,
        ..Input::default()
    };
    let mut top: f32 = 0.0;
    for _ in 0..100 {
        runtime.step(0.01);
        runtime.world.resource_mut::<Input>().jump = false;
        top = top.max(runtime.world.resource::<Player>().pos[1]);
    }
    assert!(top > 0.8 && top <= 0.9, "{top}");
}

#[test]
fn a_script_s_pulse_shakes_the_controller() {
    let wasm = module(
        &["pulse"],
        r#"(func (export "update")
             (call $pulse (i32.const 2) (f32.const 9) (f32.const 0.5) (f32.const -3))
             (call $pulse (i32.const 3) (f32.const 1) (f32.const 1) (f32.const 1)))"#,
    );
    let world = scripted(civbb_corpus::world(), wasm, Limits::default());
    let mut vr = runtime(&world);
    vr.world.init_resource::<Haptics>();
    until(&mut vr, DT, |r| r.world.resource::<Haptics>().0[1].is_some());
    let expected = Pulse {
        seconds: 1.0,
        frequency: 0.0,
        amplitude: 0.5,
    };
    assert_eq!(vr.world.resource::<Haptics>().0, [None, Some(expected)]);

    // Without controllers there is nothing to shake, and nothing is missing from what is shown.
    let mut desktop = runtime(&world);
    until(&mut desktop, DT, |r| scripts(r).ready());
    for _ in 0..20 {
        desktop.step(DT);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(scripts(&desktop).unshown().is_empty());
    assert_eq!(scripts(&desktop).trouble(), None);
}

/// Object 2: how many are there, the local player's number and the master's. Object 3: the first three numbers. Object
/// 4: how many there were at the start. Object 5: the lengths of the first three names.
const CROWD: &str = r#"
  (func $where (param $what i32) (result f32) (local $i i32) (local $p i32) (local $found f32)
    (loop $next
      (local.set $p (call $player_at (local.get $i)))
      (if (f32.eq (call $player_number (local.get $p) (local.get $what)) (f32.const 1))
        (then (local.set $found (f32.convert_i32_s (local.get $p)))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br_if $next (i32.lt_s (local.get $i) (i32.const 3))))
    local.get $found)
  (func $numbers (param $i i32) (result f32) (f32.convert_i32_s (call $player_at (local.get $i))))
  (func $name (param $i i32) (result f32)
    (f32.convert_i32_s (call $player_name_length (call $player_at (local.get $i)))))
  (func (export "start")
    (call $set_local_position (i32.const 4) (f32.convert_i32_s (call $player_count)) (f32.const 0) (f32.const 0)))
  (func (export "update")
    (call $set_local_position (i32.const 2)
      (f32.convert_i32_s (call $player_count)) (call $where (i32.const 1)) (call $where (i32.const 2)))
    (call $set_local_position (i32.const 3)
      (call $numbers (i32.const 0)) (call $numbers (i32.const 1)) (call $numbers (i32.const 2)))
    (call $set_local_position (i32.const 5)
      (call $name (i32.const 0)) (call $name (i32.const 1)) (call $name (i32.const 2))))
"#;

fn crowd_world() -> Handle {
    world(4, module(&WHO_IMPORTS[..5], CROWD))
}

/// The number scripts know `runtime`'s player by, once it has joined.
fn number(runtime: &Runtime) -> Option<f32> {
    match runtime.world.resource::<Network>().status {
        Status::Joined(you) => Some(f32::from(you.0) + 1.0),
        _ => None,
    }
}

/// Steps all until `done`.
fn together(all: &mut [&mut Runtime], mut done: impl FnMut(&[&mut Runtime]) -> bool) {
    let start = Instant::now();
    // At least one step: an island stands nowhere before it.
    loop {
        for runtime in all.iter_mut() {
            runtime.step(DT);
        }
        if done(all) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "not in time");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Somebody else in `node`'s instance, standing.
fn other(node: &civbb_node::Node) -> Runtime {
    let mut runtime = online(node, &lean(), &[]);
    runtime.world.resource_mut::<Input>().forward = 0.0;
    together(&mut [&mut runtime], |all| number(all[0]).is_some());
    runtime
}

/// A player of [`crowd_world`] in `node`'s instance, who asks `names` for names.
fn watcher(node: &civbb_node::Node, names: Option<Ask>) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_world(&crowd_world());
    runtime.add_player();
    dress(&mut runtime);
    let link = civbb_client::net::Link::connect(civbb_client::net::Connect {
        addr: node.addr,
        certificate: node.certificate.as_ref().to_vec(),
        place: civbb_protocol::InstanceId(1).into(),
    });
    runtime.add_network(link.expect("network thread"));
    if let Some(ask) = names {
        runtime.add_names(ask);
    }
    runtime
}

#[test]
fn others_join_and_leave_for_the_scripts() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let mut b = other(&node);
    let mut a = watcher(&node, None);
    let first = number(&b).expect("joined");
    together(&mut [&mut a, &mut b], |all| read(all[0], 1)[0] == 2.0);
    let own = number(&a).expect("joined");
    assert!(first < own);
    // The first frame already had both.
    assert_eq!(read(&a, 3)[0], 2.0);
    assert!(close(read(&a, 1), [2.0, own, first]), "{:?}", read(&a, 1));
    assert!(close(read(&a, 2), [first, own, 0.0]), "{:?}", read(&a, 2));

    drop(b);
    together(&mut [&mut a], |all| read(all[0], 1)[0] == 1.0);
    assert!(close(read(&a, 1), [1.0, own, own]), "{:?}", read(&a, 1));

    let mut c = other(&node);
    together(&mut [&mut a, &mut c], |all| read(all[0], 1)[0] == 2.0);
    assert_eq!(read(&a, 1)[1], own);
}

#[test]
fn a_name_is_waited_for_a_while() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = server(&rt);
    let mut b = other(&node);
    let answers = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&answers);
    let ask: Ask = Arc::new(move |who| {
        while !gate.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(who.iter().map(|&w| (w, "Somebody else".to_owned())).collect())
    });
    let mut a = watcher(&node, Some(ask));
    let joined = Instant::now();
    together(&mut [&mut a, &mut b], |_| joined.elapsed() > Duration::from_secs(1));
    assert_eq!(read(&a, 3)[0], 0.0, "no frame before the name");
    answers.store(true, SeqCst);
    together(&mut [&mut a, &mut b], |all| read(all[0], 3)[0] == 2.0);
    let own = "Player 2".len() as f32;
    let long = "Somebody else".len() as f32;
    together(&mut [&mut a, &mut b], |all| close(read(all[0], 4), [long, own, 0.0]));

    // Somebody new is left out while waited for, then comes without a name.
    answers.store(false, SeqCst);
    let mut c = other(&node);
    let came = Instant::now();
    together(&mut [&mut a, &mut b, &mut c], |_| {
        came.elapsed() > Duration::from_secs(1)
    });
    assert_eq!(read(&a, 1)[0], 2.0);
    together(&mut [&mut a, &mut b, &mut c], |all| read(all[0], 1)[0] == 3.0);
    assert!(came.elapsed() > Duration::from_millis(2500), "{:?}", came.elapsed());
    assert!(close(read(&a, 4), [long, own, own]), "{:?}", read(&a, 4));
    answers.store(true, SeqCst);
    together(&mut [&mut a, &mut b, &mut c], |all| {
        close(read(all[0], 4), [long, own, long])
    });
}
