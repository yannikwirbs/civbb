//! Taking, holding, using and letting go of a world's pickups (ADRs 0303, 0306).

use std::time::Duration;

use civbb_client::controls::Controls;
use civbb_client::frame::Runtime;
use civbb_client::menu::Overlay;
use civbb_client::player::{Input, Player};
use civbb_client::scripts::Scripts;
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::{Pose, add, conj, length, mul, rotate, sub};
use civbb_format::math::Vec3;
use civbb_format::world::{ScriptObject, Scripts as Listed, StartValue};
use civbb_format::{BlobId, Document, Role};
use civbb_script_host::Limits;
use civbb_xr::{Fingers, Poses};

use crate::press::{document, module, posef, runtime, settle};
use crate::toys::lean;

const DT: f32 = 0.1;

/// The first pickup's node, the script's handle 3; node 1 is the marker.
const THING: usize = 2;

/// Logs, for each event, its number, then holder, hand and owner of its object; shows on the marker where it reads the
/// first pickup before `update` does anything else.
fn watching(update: &str) -> Vec<u8> {
    let imports = [
        "get_number",
        "owner",
        "log",
        "key",
        "position",
        "set_local_position",
        "set_active",
        "drop",
    ];
    module(
        &imports,
        &format!(
            r#"(func (export "wants") (param $o i32) (result i32) (i32.eq (local.get $o) (i32.const 4)))
            (func $at (param i32 i32) local.get 0 local.get 1 i32.const 48 i32.add i32.store16)
            (func (export "event") (param $e i32) (param $o i32)
              i32.const 0 local.get $e call $at
              i32.const 2 local.get $o i32.const 23 call $get_number i32.trunc_f32_s call $at
              i32.const 4 local.get $o i32.const 24 call $get_number i32.trunc_f32_s call $at
              i32.const 6 local.get $o call $owner call $at
              i32.const 0 i32.const 4 call $log)
            (func (export "update")
              i32.const 2 i32.const 3 call $position call $set_local_position
              {update})"#
        ),
    )
}

/// An upright rectangle from `lo` to `hi` in `node`'s space.
fn board(document: &mut Document, node: u32, lo: [f32; 2], hi: [f32; 2]) {
    let mut mesh = document.meshes[0].clone();
    mesh.node = node;
    mesh.positions = vec![
        [lo[0], lo[1], 0.0],
        [lo[0], hi[1], 0.0],
        [hi[0], hi[1], 0.0],
        [hi[0], lo[1], 0.0],
    ];
    document.meshes.push(mesh);
}

fn scripted(document: &mut Document, pickups: &[u32], values: Vec<(u32, StartValue)>) {
    let Role::World(world) = &mut document.role else {
        unreachable!("a world")
    };
    let objects = pickups.iter().map(|&node| ScriptObject {
        node,
        kinds: 1 << 11,
        values: values.clone(),
    });
    world.scripts = Some(Listed {
        module: BlobId([0; 32]),
        assets: Vec::new(),
        objects: objects.collect(),
    });
}

/// A board 0.2 m wide, ahead of the player at the height of the eyes.
fn lone() -> Document {
    let mut document = document(&[([0.0, 1.4, 1.5], 0)], &[]);
    board(&mut document, 2, [-0.1, -0.6], [0.1, 0.6]);
    scripted(&mut document, &[2], Vec::new());
    document
}

/// [`runtime`] of a player with an avatar, whose arms and hands show.
fn player(document: Document, wasm: Vec<u8>, limits: Limits) -> Runtime {
    let mut runtime = runtime(document, wasm, limits);
    runtime.add_toys(None);
    runtime.extract_to_snapshot();
    let e = runtime.spawn_package(&lean(), 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    settle(&mut runtime);
    runtime
}

fn desk(update: &str) -> Runtime {
    player(lone(), watching(update), Limits::default())
}

fn at(runtime: &Runtime, node: usize) -> Vec3 {
    let m = runtime.islands()[0].matrix(node as u32);
    [m[12], m[13], m[14]]
}

fn holds(runtime: &Runtime, hand: usize) -> Option<u32> {
    runtime.world.resource::<Scripts>().holds(hand)
}

/// The events so far, as [`watching`] logs them.
fn events(runtime: &Runtime) -> Vec<String> {
    runtime.world.resource::<Scripts>().lines().to_vec()
}

fn kinds(runtime: &Runtime) -> String {
    events(runtime).iter().map(|l| &l[..1]).collect()
}

/// Q (0) or R (1), once.
fn key(runtime: &mut Runtime, hand: usize) {
    runtime.world.resource_mut::<Input>().take[hand] = true;
    settle(runtime);
}

fn code(runtime: &mut Runtime, code: i32, down: bool) {
    runtime.world.resource_mut::<Controls>().set(code, down);
    settle(runtime);
}

/// Where the thing is from the right wrist, along its axes.
fn from_wrist(runtime: &Runtime) -> Vec3 {
    let wrist = runtime.islands()[1].wrist(1);
    rotate(conj(wrist.rot), sub(at(runtime, THING), wrist.pos))
}

fn close(a: Vec3, b: Vec3) -> bool {
    length(sub(a, b)) < 1e-3
}

fn rings(runtime: &Runtime) -> usize {
    runtime.world.resource::<Overlay>().presses.len()
}

#[test]
fn the_desktop_player_takes_carries_and_lets_go() {
    let mut runtime = desk("");
    assert_eq!(rings(&runtime), 1);
    let lay = at(&runtime, THING);
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), Some(2));
    assert_eq!(rings(&runtime), 0);
    assert_eq!(kinds(&runtime), "1");
    assert!(length(sub(at(&runtime, THING), lay)) > 0.5);
    let offset = from_wrist(&runtime);
    let before = at(&runtime, THING);
    for _ in 0..3 {
        runtime.world.resource_mut::<Input>().forward = 1.0;
        runtime.step(DT);
        // Where the wrist is in the same frame.
        assert!(close(from_wrist(&runtime), offset));
    }
    assert!(at(&runtime, THING)[2] - before[2] > 0.3);
    runtime.world.resource_mut::<Input>().forward = 0.0;
    settle(&mut runtime);
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), None);
    assert_eq!(kinds(&runtime), "12");
    let left = at(&runtime, THING);
    runtime.world.resource_mut::<Player>().yaw = 1.0;
    settle(&mut runtime);
    assert!(close(at(&runtime, THING), left));
}

#[test]
fn the_script_reads_where_the_hand_has_it_and_who_holds_it() {
    let mut runtime = desk("");
    key(&mut runtime, 1);
    assert_eq!(events(&runtime), ["1121"]);
    assert!(close(at(&runtime, 1), at(&runtime, THING)));
    key(&mut runtime, 1);
    assert_eq!(events(&runtime), ["1121", "2001"]);
    assert!(close(at(&runtime, 1), at(&runtime, THING)));
}

#[test]
fn a_script_that_moves_it_too_loses() {
    // Writes a place for as long as it believes the object held.
    let mut runtime = desk(
        r#"(if (f32.ne (call $get_number (i32.const 3) (i32.const 23)) (f32.const 0)) (then
             (call $set_local_position (i32.const 3) (f32.const 7) (f32.const 7) (f32.const 7))))"#,
    );
    key(&mut runtime, 1);
    let offset = from_wrist(&runtime);
    settle(&mut runtime);
    assert!(close(from_wrist(&runtime), offset) && at(&runtime, THING)[1] < 3.0);
    // Let go while the answer to a frame from before is on its way.
    runtime.step(DT);
    std::thread::sleep(Duration::from_millis(100));
    let held = at(&runtime, THING);
    runtime.world.resource_mut::<Input>().take[1] = true;
    runtime.step(DT);
    assert!(close(at(&runtime, THING), held), "{:?} {held:?}", at(&runtime, THING));
    settle(&mut runtime);
    assert!(close(at(&runtime, THING), held));
    assert!(close(at(&runtime, 1), held), "{:?} {held:?}", at(&runtime, 1));
}

#[test]
fn the_mouse_and_the_trigger_use_it() {
    let mut runtime = desk("");
    key(&mut runtime, 1);
    code(&mut runtime, 323, true);
    code(&mut runtime, 323, false);
    assert_eq!(kinds(&runtime), "134");
    code(&mut runtime, 323, true);
    key(&mut runtime, 1);
    assert_eq!(kinds(&runtime), "134342");
    code(&mut runtime, 323, false);
    assert_eq!(kinds(&runtime), "134342");
}

#[test]
fn a_script_lets_go_of_it_and_so_does_switching_it_off() {
    // H drops it, M switches it off.
    let update = r#"(if (i32.and (call $key (i32.const 104)) (i32.const 2)) (then (call $drop (i32.const 3))))
        (if (i32.and (call $key (i32.const 109)) (i32.const 2)) (then
          (call $set_active (i32.const 3) (i32.const 0))))"#;
    for with in [104, 109] {
        let mut runtime = desk(update);
        key(&mut runtime, 1);
        code(&mut runtime, with, true);
        assert_eq!((holds(&runtime, 1), kinds(&runtime)), (None, "12".into()), "{with}");
    }
}

#[test]
fn what_is_not_pickupable_is_not_taken_but_kept() {
    let mut document = lone();
    scripted(&mut document, &[2], vec![(19, StartValue::Number(0.0))]);
    let mut runtime = player(document, watching(""), Limits::default());
    assert_eq!(rings(&runtime), 0);
    key(&mut runtime, 1);
    assert_eq!((holds(&runtime, 1), kinds(&runtime)), (None, String::new()));
}

#[test]
fn a_pickup_blocks_nobody_but_is_met_by_the_ray() {
    for trigger in [false, true] {
        // A second board behind the first.
        let mut document = document(&[([0.0, 1.4, 1.5], 0), ([0.0, 1.4, 2.5], 0)], &[]);
        board(&mut document, 2, [-0.4, -0.6], [0.4, 1.0]);
        board(&mut document, 3, [-0.5, -0.6], [0.5, 0.6]);
        let values = if trigger {
            vec![(3, StartValue::Number(1.0))]
        } else {
            Vec::new()
        };
        scripted(&mut document, &[2, 3], values);
        let mut runtime = player(document, watching(""), Limits::default());
        key(&mut runtime, 1);
        assert_eq!(holds(&runtime, 1), Some(2), "{trigger}");
        // What is behind the held one is pressed,
        runtime.world.resource_mut::<Input>().interact = true;
        settle(&mut runtime);
        assert_eq!(kinds(&runtime), "10", "{trigger}");
        // and taken with the other hand.
        key(&mut runtime, 0);
        assert_eq!((holds(&runtime, 0), holds(&runtime, 1)), (Some(3), Some(2)));
        key(&mut runtime, 0);
        key(&mut runtime, 1);
        for _ in 0..30 {
            runtime.world.resource_mut::<Input>().forward = 1.0;
            runtime.step(DT);
        }
        let z = runtime.world.resource::<Player>().pos[2];
        assert!(z > 3.0, "{trigger}: {z}");
    }
}

#[test]
fn a_child_of_a_turned_and_stretched_parent_comes_to_the_hand() {
    let mut document = document(&[([0.0, 1.4, 1.5], 0), ([0.0; 3], 2)], &[]);
    let parent = &mut document.hierarchy.nodes[2].rest;
    let half = std::f32::consts::FRAC_1_SQRT_2;
    (parent.rotation, parent.scale) = ([0.0, 0.0, half, half], [2.0, 0.5, 1.0]);
    board(&mut document, 3, [-0.3, -0.3], [0.3, 0.3]);
    scripted(&mut document, &[3], Vec::new());
    let mut runtime = player(document, watching(""), Limits::default());
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), Some(3));
    let wrist = runtime.islands()[1].wrist(1);
    let there = at(&runtime, 3);
    assert!(length(sub(there, wrist.pos)) < 0.3, "{there:?} {:?}", wrist.pos);
}

#[test]
fn a_stopped_module_empties_the_hands() {
    let mut runtime = desk(r#"(if (i32.and (call $key (i32.const 104)) (i32.const 2)) (then unreachable))"#);
    key(&mut runtime, 1);
    code(&mut runtime, 104, true);
    assert!(runtime.world.resource::<Scripts>().trouble().is_some());
    assert_eq!(holds(&runtime, 1), None);
    key(&mut runtime, 1);
    assert_eq!((holds(&runtime, 1), rings(&runtime)), (None, 0));
}

#[test]
fn many_quick_takes_lose_no_drop() {
    // Each frame takes the module some milliseconds.
    let slow = r#"(local $i i32) (loop $on
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br_if $on (i32.lt_u (local.get $i) (i32.const 3000000))))"#;
    let wasm = module(
        &["log"],
        &format!(
            r#"(func (export "event") (param $e i32) (param i32)
                 i32.const 0 local.get $e i32.const 48 i32.add i32.store16 i32.const 0 i32.const 1 call $log)
               (func (export "update") {slow})"#
        ),
    );
    let limits = Limits {
        update_fuel: u64::MAX / 2,
        update_time: Duration::from_secs(2),
        ..Limits::default()
    };
    let mut runtime = player(lone(), wasm, limits);
    for _ in 0..60 {
        if holds(&runtime, 1).is_none() {
            runtime.world.resource_mut::<Input>().take[1] = true;
            runtime.step(0.001);
        }
        runtime.world.resource_mut::<Input>().take[1] = true;
        runtime.step(0.001);
    }
    settle(&mut runtime);
    std::thread::sleep(Duration::from_secs(1));
    settle(&mut runtime);
    let got = kinds(&runtime);
    assert!(!got.is_empty() && got == "12".repeat(got.len() / 2), "{got}");
}

/// The headset at the origin, both hands at `grips` in the play space, closed where `closed`.
fn vr(runtime: &mut Runtime, grips: [Vec3; 2], closed: [bool; 2], trigger: f32) {
    let fingers = |closed| {
        Some(Fingers {
            squeeze: if closed { 1.0 } else { 0.0 },
            trigger,
            ..Fingers::default()
        })
    };
    runtime.world.insert_resource(HeadsetPoses(Poses {
        head: Some(posef([0.0, 1.6, 0.0])),
        grips: grips.map(|g| Some(posef(g))),
        aims: grips.map(|g| Some(posef(g))),
        fingers: closed.map(fingers),
        ..Poses::default()
    }));
    settle(runtime);
}

/// Moves the play space's grip of hand `h` until the wrist is at `to`.
fn reach(runtime: &mut Runtime, grips: &mut [Vec3; 2], closed: [bool; 2], h: usize, to: Vec3) {
    for _ in 0..3 {
        let [x, y, z] = sub(to, runtime.islands()[1].wrist(h).pos);
        grips[h] = add(grips[h], [-x, y, -z]);
        vr(runtime, *grips, closed, 0.0);
    }
}

#[test]
fn in_vr_a_hand_that_closes_takes_what_it_touches_or_points_at() {
    // A rod of a metre from its node along +X.
    let mut document = document(&[([-0.9, 1.1, 0.45], 0)], &[]);
    board(&mut document, 2, [0.0, -0.01], [1.0, 0.01]);
    scripted(&mut document, &[2], Vec::new());
    let mut runtime = player(document, watching(""), Limits::default());
    runtime.add_headset(Vr::default());
    let mut grips = [[-0.25, 1.1, -0.35], [0.25, 1.1, -0.35]];
    vr(&mut runtime, grips, [false; 2], 0.0);
    reach(&mut runtime, &mut grips, [false; 2], 1, [0.1, 1.1, 0.45]);
    let lay = at(&runtime, THING);
    assert_eq!(rings(&runtime), 1);
    vr(&mut runtime, grips, [false, true], 0.0);
    assert_eq!(holds(&runtime, 1), Some(2));
    // Taken by its end, where it was touched.
    assert!(
        length(sub(at(&runtime, THING), lay)) < 0.15,
        "{:?} {lay:?}",
        at(&runtime, THING)
    );
    let turned = |r: &Runtime| mul(conj(r.islands()[1].wrist(1).rot), r.islands()[0].world()[THING].rot);
    let (offset, turn) = (from_wrist(&runtime), turned(&runtime));
    reach(&mut runtime, &mut grips, [false, true], 1, [0.3, 1.3, 0.45]);
    assert!(close(from_wrist(&runtime), offset));
    let now = turned(&runtime);
    assert!(
        turn.iter().zip(now).all(|(a, b)| (a - b).abs() < 1e-3),
        "{turn:?} {now:?}"
    );
    vr(&mut runtime, grips, [false, true], 1.0);
    assert_eq!(kinds(&runtime), "13");
    // The other hand takes it over.
    let end = runtime.islands()[0].place(THING as u32, [0.75, 0.0, 0.0]);
    reach(&mut runtime, &mut grips, [false, true], 0, end);
    vr(&mut runtime, grips, [true, true], 0.0);
    assert_eq!(
        (holds(&runtime, 0), holds(&runtime, 1)),
        (Some(2), None),
        "{:?}",
        events(&runtime)
    );
    assert!(kinds(&runtime).ends_with("21"), "{:?}", events(&runtime));
    vr(&mut runtime, grips, [false; 2], 0.0);
    assert_eq!(holds(&runtime, 0), None);
    // Pointed at from afar, what the ray meets comes to the palm.
    let mut runtime = player(lone(), watching(""), Limits::default());
    runtime.add_headset(Vr::default());
    let grips = [[-0.25, 1.4, -0.35], [0.0, 1.4, -0.35]];
    vr(&mut runtime, grips, [false; 2], 0.0);
    vr(&mut runtime, grips, [false, true], 0.0);
    assert_eq!(holds(&runtime, 1), Some(2), "{}", rings(&runtime));
    let wrist = runtime.islands()[1].wrist(1).pos;
    assert!(
        length(sub(at(&runtime, THING), wrist)) < 0.7,
        "{:?} {wrist:?}",
        at(&runtime, THING)
    );
}
