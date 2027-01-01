//! Seats that go with what a world's scripts move, seats switched off, and two on one seat (ADR 0307).

use std::f32::consts::FRAC_PI_2;
use std::time::{Duration, Instant};

use civbb_client::extract::Camera;
use civbb_client::frame::Runtime;
use civbb_client::net::{Network, Status};
use civbb_client::package::{Handle, Package};
use civbb_client::player::{Input, Player, View};
use civbb_client::station::Station;
use civbb_client::vr::{Vr, stage};
use civbb_core::math::{Pose, length, rotate, sub};
use civbb_format::Role;
use civbb_format::hierarchy::Hierarchy;
use civbb_format::math::Vec3;
use civbb_format::world::{Station as Declared, World};
use civbb_script_host::Limits;

use crate::scripts::{module, node, point, press, runtime, scripted, scripts, settle, until};

const DT: f32 = 1.0 / 60.0;
/// The nodes of [`cart`]: the script moves the first, handle 2, and the seat and the exit hang from it.
const CART: usize = 1;
const SEAT: usize = 2;
const EXIT: usize = 3;
/// The E key, as the scripts know it.
const KEY: i32 = 101;

/// While the key is held, the cart drives 1 m/s along +Z for up to 2 m.
const DRIVE: &str = r#"(global $t (mut f32) (f32.const 0))
    (func (export "update")
      (if (i32.and (call $key (i32.const 101)) (i32.const 1)) (then
        (global.set $t (f32.add (global.get $t) (f32.min (call $time_delta) (f32.const 0.1))))
        (call $set_local_position (i32.const 2) (f32.const 0) (f32.const 0)
          (f32.min (global.get $t) (f32.const 2))))))"#;

fn lean() -> Handle {
    Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new())
}

fn eye(package: &Handle) -> f32 {
    package.avatar.avatar().expect("an avatar").viewpoint[1]
}

/// The player sitting on the seat of a cart, which `body` of a module with `imports` drives.
fn cart(imports: &[&str], body: &str, before: impl FnOnce(&mut Runtime)) -> Runtime {
    let mut document = civbb_corpus::world();
    let root = document.hierarchy.nodes[0].clone();
    let nodes = vec![
        root,
        node([0.0; 3], 0),
        node([0.0, 0.5, 1.0], CART as u32),
        node([1.0, 0.0, 1.0], CART as u32),
    ];
    document.hierarchy = Hierarchy { nodes };
    document.meshes.truncate(1);
    document.role = Role::World(World {
        stations: vec![Declared {
            seat: SEAT as u32,
            exit: EXIT as u32,
            seated: false,
        }],
        ..World::default()
    });
    let mut runtime = runtime(&scripted(document, module(imports, body), Limits::default()));
    let avatar = runtime.spawn_package(&lean(), 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(avatar);
    before(&mut runtime);
    until(&mut runtime, DT, |r| scripts(r).ready());
    sit(&mut runtime);
    assert!(player(&runtime).station.is_some(), "sits");
    runtime
}

fn driven() -> Runtime {
    cart(&["key", "time_delta", "set_local_position"], DRIVE, |_| {})
}

fn player(r: &Runtime) -> Player {
    *r.world.resource::<Player>()
}

fn sit(r: &mut Runtime) {
    r.world.resource_mut::<Input>().interact = true;
    r.step(DT);
}

fn avatar_at(r: &Runtime) -> Pose {
    r.islands()[1].origin
}

/// Drives for 1.2 s of the script's time, calling `check` after every step.
fn drive(runtime: &mut Runtime, mut check: impl FnMut(&Runtime)) {
    press(runtime, KEY, true);
    let start = Instant::now();
    while point(runtime, SEAT, [0.0; 3])[2] < 2.2 {
        assert!(start.elapsed() < Duration::from_secs(20), "drives in time");
        runtime.step(DT);
        check(runtime);
        std::thread::sleep(Duration::from_millis(2));
    }
    press(runtime, KEY, false);
}

#[test]
fn a_rider_is_on_the_seat_in_every_frame() {
    let mut runtime = driven();
    let from = avatar_at(&runtime).pos;
    drive(&mut runtime, |r| {
        let (at, seat) = (avatar_at(r).pos, point(r, SEAT, [0.0; 3]));
        assert!(length(sub(at, seat)) < 1e-3, "{at:?} {seat:?}");
    });
    assert!(length(sub(avatar_at(&runtime).pos, from)) > 1.0);
}

#[test]
fn the_view_rides_along() {
    let mut runtime = cart(&["key", "time_delta", "set_local_position"], DRIVE, |r| {
        r.world.resource_mut::<Player>().view = View::First;
    });
    let seen = |r: &Runtime| sub(r.world.resource::<Camera>().eye, avatar_at(r).pos);
    let was = seen(&runtime);
    drive(&mut runtime, |r| {
        assert!(length(sub(seen(r), was)) < 1e-3, "{:?} {was:?}", seen(r))
    });

    let mut runtime = cart(&["key", "time_delta", "set_local_position"], DRIVE, |r| {
        r.add_headset(Vr::default());
    });
    drive(&mut runtime, |r| {
        let got = r.world.resource::<Camera>().stage.expect("a play space");
        let want = stage(&player(r), &r.world.resource::<Vr>().play, 1.0);
        assert!(length(sub(got.pos, want.pos)) < 1e-3, "{got:?} {want:?}");
    });
}

#[test]
fn a_turning_seat_turns_who_sits_in_it() {
    let turn = r#"(func (export "update")
      (if (i32.and (call $key (i32.const 101)) (i32.const 1)) (then
        (call $set_local_rotation (i32.const 2)
          (f32.const 0) (f32.const 0.70710677) (f32.const 0) (f32.const 0.70710677)))))"#;
    let mut runtime = cart(&["key", "set_local_rotation"], turn, |_| {});
    // A yaw of the player's own on top of the seat's.
    runtime.world.resource_mut::<Player>().yaw += 0.3;
    runtime.step(DT);
    let ahead = |r: &Runtime| sub(point(r, SEAT, [0.0, 0.0, 1.0]), point(r, SEAT, [0.0; 3]));
    let faces = |r: &Runtime| rotate(avatar_at(r).rot, [0.0, 0.0, 1.0]);
    let (seat, body) = (ahead(&runtime), faces(&runtime));
    press(&mut runtime, KEY, true);
    until(&mut runtime, DT, |r| length(sub(ahead(r), seat)) > 1.0);
    let station = player(&runtime).station.expect("still sits");
    assert!((station.yaw.abs() - FRAC_PI_2).abs() < 1e-4, "{station:?}");
    let by = |v: Vec3| rotate([0.0, (station.yaw / 2.0).sin(), 0.0, (station.yaw / 2.0).cos()], v);
    assert!(length(sub(ahead(&runtime), by(seat))) < 1e-3, "{:?}", ahead(&runtime));
    assert!(length(sub(faces(&runtime), by(body))) < 1e-3, "{:?}", faces(&runtime));
    assert!((player(&runtime).yaw - station.yaw - 0.3).abs() < 1e-4);
}

#[test]
fn getting_off_is_at_the_exit_where_it_is_now() {
    let mut runtime = driven();
    drive(&mut runtime, |_| {});
    settle(&mut runtime);
    let exit = point(&runtime, EXIT, [0.0; 3]);
    assert!(exit[2] > 2.0, "{exit:?}");
    runtime.world.resource_mut::<Input>().jump = true;
    runtime.step(DT);
    let p = player(&runtime);
    assert!(p.station.is_none() && length(sub(p.pos, exit)) < 1e-3, "{p:?} {exit:?}");
}

#[test]
fn a_seat_switched_off_lets_go_and_takes_nobody() {
    let off = r#"(func (export "update") (call $set_active (i32.const 2)
      (i32.eqz (i32.and (call $key (i32.const 101)) (i32.const 1)))))"#;
    let mut runtime = cart(&["key", "set_active"], off, |_| {});
    let faced = player(&runtime).yaw;
    runtime.world.resource_mut::<Player>().aside = 0.5;
    press(&mut runtime, KEY, true);
    until(&mut runtime, DT, |r| !r.islands()[0].active()[SEAT]);
    let p = player(&runtime);
    let exit = point(&runtime, EXIT, [0.0; 3]);
    assert!(p.station.is_none() && length(sub(p.pos, exit)) < 1e-3, "{p:?} {exit:?}");
    assert_eq!(avatar_at(&runtime).pos, p.pos);
    assert!((p.yaw - faced - 0.5).abs() < 1e-5 && p.aside == 0.0, "{p:?}");
    runtime.world.resource_mut::<Player>().pos = [0.0; 3];
    sit(&mut runtime);
    assert!(player(&runtime).station.is_none(), "takes nobody");
    press(&mut runtime, KEY, false);
    until(&mut runtime, DT, |r| r.islands()[0].active()[SEAT]);
    sit(&mut runtime);
    assert!(player(&runtime).station.is_some());
}

#[test]
fn a_small_player_reaches_the_bench() {
    let seat = civbb_corpus::world::SEAT;
    let package = lean();
    let mut runtime = Runtime::default();
    runtime.add_player();
    let avatar = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.spawn(Station {
        seat,
        yaw: 0.0,
        exit: civbb_corpus::world::EXIT,
        seated: true,
    });
    let mut p = runtime.world.resource_mut::<Player>();
    (p.island, p.eye_height) = (Some(avatar), Some(0.2 * eye(&package)));
    for (beside, sits) in [(1.6, false), (1.0, true)] {
        runtime.world.resource_mut::<Player>().pos = [seat[0] + beside, 0.0, seat[2]];
        sit(&mut runtime);
        let p = player(&runtime);
        assert!((p.scale - 0.2).abs() < 1e-5);
        assert_eq!(p.station.is_some(), sits, "{beside} m: {p:?}");
    }
}

#[test]
fn two_who_sit_down_at_once_do_not_both_stay() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let node = crate::remote::node(&rt);
    let package = crate::remote::lean();
    let mut clients = [(); 2].map(|()| crate::remote::online(&node, &package, &[&package]));
    let seat = Station {
        seat: [0.0, 0.5, 0.0],
        yaw: 0.0,
        exit: [0.0, 0.0, 2.0],
        seated: true,
    };
    for r in &mut clients {
        r.world.spawn(seat);
    }
    let step = |clients: &mut [Runtime; 2]| {
        for r in clients {
            r.step(DT);
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let start = Instant::now();
    while !clients
        .iter()
        .all(|r| r.world.resource::<Network>().sent > 0 && r.islands().len() == 2)
    {
        assert!(start.elapsed() < Duration::from_secs(20), "both see each other in time");
        step(&mut clients);
    }
    for (r, x) in clients.iter_mut().zip([-0.6, 0.6]) {
        r.world.resource_mut::<Player>().pos = [x, 0.0, 0.0];
        r.world.resource_mut::<Input>().interact = true;
    }
    step(&mut clients);
    assert!(clients.iter().all(|r| player(r).station.is_some()), "both sit");
    for r in &mut clients {
        r.world.resource_mut::<Player>().aside = 0.5;
    }
    let number = |r: &Runtime| match r.world.resource::<Network>().status {
        Status::Joined(id) => id,
        ref other => panic!("{other:?}"),
    };
    clients.sort_by_key(number);
    let start = Instant::now();
    while player(&clients[1]).station.is_some() {
        assert!(start.elapsed() < Duration::from_secs(5), "the higher number gets up");
        step(&mut clients);
    }
    let p = player(&clients[1]);
    assert!(
        (p.yaw - 0.5).abs() < 1e-5 && p.aside == 0.0,
        "facing where it looked: {p:?}"
    );
    // At the exit, or a step on from it: these players walk.
    assert!(length(sub(player(&clients[1]).pos, seat.exit)) < 0.1);
    for _ in 0..180 {
        step(&mut clients);
        assert!(player(&clients[0]).station.is_some(), "the lower number stays");
    }
}
