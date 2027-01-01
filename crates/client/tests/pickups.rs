//! Taking, holding, using and letting go of a world's pickups (ADRs 0303, 0306).

use std::time::Duration;

use civbb_client::controls::Controls;
use civbb_client::frame::Runtime;
use civbb_client::grabs::Grabs;
use civbb_client::menu::{ExpressionMenu, Overlay};
use civbb_client::package::Package;
use civbb_client::player::{Input, Player, View};
use civbb_client::scripts::Scripts;
use civbb_client::toys::shape::TALL;
use civbb_client::toys::{Folder, Toys};
use civbb_client::vr::{HeadsetPoses, Vr};
use civbb_core::math::{Pose, add, conj, length, mul, rotate, sub};
use civbb_format::math::Vec3;
use civbb_format::world::{ScriptObject, Scripts as Listed, StartValue, Station};
use civbb_format::{BlobId, Document, Role};
use civbb_protocol::thing::Spot;
use civbb_script_host::Limits;
use civbb_xr::{Fingers, Poses, xr};

use crate::hands_touch::hanging;
use crate::press::{document, module, posef, put, runtime, settle};
use crate::toys::{Dir, SCREEN, item, lean, offered, open_items, press, things, until};

const DT: f32 = 0.1;

/// The first pickup's node, the script's handle 3; node 1 is the marker.
const THING: usize = 2;

/// Logs, for each event, its number, then holder, hand and owner of its object; shows on the marker where it reads the
/// first pickup before `update` does anything else.
pub(crate) fn watching(update: &str) -> Vec<u8> {
    let imports = [
        "get_number",
        "owner",
        "log",
        "key",
        "position",
        "set_local_position",
        "set_active",
        "drop",
        "set_number",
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
pub(crate) fn board(document: &mut Document, node: u32, lo: [f32; 2], hi: [f32; 2]) {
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

pub(crate) fn scripted(document: &mut Document, pickups: &[u32], values: Vec<(u32, StartValue)>) {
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
        names: Vec::new(),
    });
}

/// A board 0.2 m wide, ahead of the player at the height of the eyes.
pub(crate) fn lone() -> Document {
    let mut document = document(&[([0.0, 1.4, 1.5], 0)], &[]);
    board(&mut document, 2, [-0.1, -0.6], [0.1, 0.6]);
    scripted(&mut document, &[2], Vec::new());
    document
}

/// [`runtime`] of a player with an avatar, whose arms and hands show.
pub(crate) fn player(document: Document, wasm: Vec<u8>, limits: Limits) -> Runtime {
    player_with(document, wasm, limits, None)
}

fn player_with(document: Document, wasm: Vec<u8>, limits: Limits, folder: Option<Folder>) -> Runtime {
    let mut runtime = runtime(document, wasm, limits);
    runtime.add_toys(folder);
    runtime.extract_to_snapshot();
    let e = runtime.spawn_package(&lean(), 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    settle(&mut runtime);
    runtime
}

fn desk(update: &str) -> Runtime {
    player(lone(), watching(update), Limits::default())
}

pub(crate) fn at(runtime: &Runtime, node: usize) -> Vec3 {
    let m = runtime.islands()[0].matrix(node as u32);
    [m[12], m[13], m[14]]
}

pub(crate) fn holds(runtime: &Runtime, hand: usize) -> Option<u32> {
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
pub(crate) fn vr(runtime: &mut Runtime, grips: [Vec3; 2], closed: [bool; 2], trigger: f32) {
    let fingers = |closed| {
        Some(Fingers {
            squeeze: if closed { 1.0 } else { 0.0 },
            trigger,
            ..Fingers::default()
        })
    };
    runtime.world.insert_resource(HeadsetPoses(Poses {
        // The eyes ahead of the play space's centre as the avatar's are of its head bone: the body stays at the origin.
        head: Some(posef([0.0, 1.6, -0.083])),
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

/// [`player`] with one toy lying on the floor, a metre ahead.
fn with_toy(dir: &Dir, document: Document) -> Runtime {
    let mut runtime = player_with(document, watching(""), Limits::default(), Some(dir.folder()));
    runtime.world.resource_mut::<ExpressionMenu>().screen = SCREEN;
    until(&mut [&mut runtime], "the folder is read", |r| offered(r[0]) == 1);
    open_items(&mut runtime);
    press(&mut runtime, 5, 4);
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    settle(&mut runtime);
    assert_eq!(things(&runtime).len(), 1);
    runtime
}

fn toy_lies(runtime: &Runtime) -> bool {
    matches!(things(runtime)[0].spot, Spot::Lying(_))
}

#[test]
fn a_press_that_lets_go_of_hair_takes_no_pickup() {
    // The pickup is there while H is held.
    let mut runtime = desk(r#"(call $set_active (i32.const 3) (i32.and (call $key (i32.const 104)) (i32.const 1)))"#);
    // Another's hanging chain, its tip before the eyes.
    let eyes = lean().avatar.avatar().map_or(TALL, |a| a.viewpoint[1]);
    let mut other = hanging(Vec::new());
    other.avatar_mut().expect("an avatar").viewpoint = [0.0, TALL, 0.0];
    let pos = [0.0, eyes - 0.7, 1.0];
    let at = Pose { pos, ..Pose::IDENTITY };
    runtime.spawn_package(&Package::new(other, Vec::new()), (1 << 32) | 5, false, at);
    settle(&mut runtime);
    assert_eq!(rings(&runtime), 0);
    key(&mut runtime, 1);
    let hair = |r: &Runtime| r.world.resource::<Grabs>().holds(1);
    assert!(hair(&runtime));
    code(&mut runtime, 104, true);
    assert!(rings(&runtime) > 0, "the left hand's, or the right's");
    key(&mut runtime, 1);
    assert!(!hair(&runtime));
    assert_eq!((holds(&runtime, 1), kinds(&runtime)), (None, String::new()));
}

#[test]
fn a_pickup_looked_at_comes_before_a_toy_that_is_only_near() {
    let dir = Dir::new("pickup-near", &[item("Low", 0.0)]);
    let mut runtime = with_toy(&dir, lone());
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), Some(2));
    assert!(toy_lies(&runtime), "{:?}", things(&runtime));
    // It was near enough all along.
    key(&mut runtime, 0);
    assert!(!toy_lies(&runtime), "{:?}", things(&runtime));
}

#[test]
fn a_press_that_lets_go_of_a_pickup_takes_no_toy() {
    let dir = Dir::new("pickup-full", &[item("Low", 0.0)]);
    let mut runtime = with_toy(&dir, lone());
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), Some(2));
    key(&mut runtime, 1);
    assert_eq!((holds(&runtime, 1), kinds(&runtime)), (None, "12".into()));
    assert!(toy_lies(&runtime), "{:?}", things(&runtime));
}

#[test]
fn in_vr_a_closing_hand_takes_a_toy_or_a_pickup_not_both() {
    let dir = Dir::new("pickup-vr", &[item("Low", 0.0)]);
    let mut document = document(&[([0.0, 1.1, 0.45], 0)], &[]);
    board(&mut document, 2, [-0.1, -0.1], [0.1, 0.1]);
    scripted(&mut document, &[2], Vec::new());
    let mut runtime = with_toy(&dir, document);
    runtime.add_headset(Vr::default());
    let mut grips = [[-0.25, 1.1, -0.35], [0.25, 1.1, -0.35]];
    vr(&mut runtime, grips, [false; 2], 0.0);
    reach(&mut runtime, &mut grips, [false; 2], 1, [0.0, 1.1, 0.45]);
    assert_eq!(rings(&runtime), 1, "the pickup is touched");
    // The same hand points at the toy.
    let [x, y, z] = sub([0.0, 0.05, -1.0], grips[1]);
    let far = length([x, y, z]);
    // The turn that brings -Z to there.
    let turn = [y, -x, 0.0, far - z];
    let long = turn.iter().map(|v| v * v).sum::<f32>().sqrt();
    let [qx, qy, qz, qw] = turn.map(|v| v / long);
    for closed in [false, true] {
        let mut poses = runtime.world.resource::<HeadsetPoses>().0;
        poses.aims[1] = Some(xr::Posef {
            orientation: xr::Quaternionf {
                x: qx,
                y: qy,
                z: qz,
                w: qw,
            },
            ..posef(grips[1])
        });
        poses.fingers[1] = Some(Fingers {
            squeeze: if closed { 1.0 } else { 0.0 },
            ..Fingers::default()
        });
        runtime.world.insert_resource(HeadsetPoses(poses));
        settle(&mut runtime);
        if !closed {
            assert!(runtime.world.resource::<Toys>().targets()[1].is_some());
        }
    }
    assert!(!toy_lies(&runtime), "{:?}", things(&runtime));
    assert_eq!(holds(&runtime, 1), None);
}

#[test]
fn with_both_hands_full_the_mouse_uses_the_right_ones() {
    // A second board behind the first.
    let mut document = document(&[([0.0, 1.4, 1.5], 0), ([0.0, 1.4, 2.5], 0)], &[]);
    board(&mut document, 2, [-0.4, -0.6], [0.4, 1.0]);
    board(&mut document, 3, [-0.5, -0.6], [0.5, 0.6]);
    scripted(&mut document, &[2, 3], Vec::new());
    let mut runtime = player(document, watching(""), Limits::default());
    key(&mut runtime, 1);
    key(&mut runtime, 0);
    assert_eq!((holds(&runtime, 0), holds(&runtime, 1)), (Some(3), Some(2)));
    // Each event and the hand of its object.
    let since = |r: &Runtime, n: usize| -> Vec<String> {
        let each = events(r).into_iter().skip(n);
        each.map(|l| format!("{}{}", &l[..1], &l[2..3])).collect()
    };
    code(&mut runtime, 323, true);
    code(&mut runtime, 323, false);
    assert_eq!(since(&runtime, 2), ["32", "42"]);
    // Still held as the right hand lets go: no press for the left.
    code(&mut runtime, 323, true);
    key(&mut runtime, 1);
    assert_eq!(since(&runtime, 4), ["32", "40", "20"]);
    code(&mut runtime, 323, false);
    code(&mut runtime, 323, true);
    code(&mut runtime, 323, false);
    assert_eq!(since(&runtime, 7), ["31", "41"]);
}

#[test]
fn a_script_that_drops_it_and_puts_it_elsewhere_has_it_there() {
    let update = r#"(if (i32.and (call $key (i32.const 104)) (i32.const 2)) (then
        (call $drop (i32.const 3))
        (call $set_local_position (i32.const 3) (f32.const 0.5) (f32.const 1) (f32.const 1))))"#;
    let mut runtime = desk(update);
    key(&mut runtime, 1);
    code(&mut runtime, 104, true);
    assert_eq!((holds(&runtime, 1), kinds(&runtime)), (None, "12".into()));
    settle(&mut runtime);
    for node in [THING, 1] {
        let [x, y, z] = at(&runtime, node);
        assert!(close([x.abs(), y, z], [0.5, 1.0, 1.0]), "{node}: {x} {y} {z}");
    }
}

#[test]
fn a_chair_in_the_own_hand_is_no_seat() {
    // The chair 1 m ahead, its seat and its exit below it.
    let mut document = document(
        &[([0.0, 0.0, 1.0], 0), ([0.0, 0.0, -0.6], 2), ([1.0, 0.0, -0.6], 2)],
        &[],
    );
    board(&mut document, 2, [-0.1, 1.2], [0.1, 1.8]);
    scripted(&mut document, &[2], Vec::new());
    let Role::World(world) = &mut document.role else {
        unreachable!("a world")
    };
    world.stations = vec![Station {
        seat: 3,
        exit: 4,
        seated: false,
    }];
    let mut runtime = player(document, watching(""), Limits::default());
    let seated = |r: &Runtime| r.world.resource::<Player>().station.is_some();
    let sit = |r: &mut Runtime| {
        r.world.resource_mut::<Input>().interact = true;
        settle(r);
    };
    sit(&mut runtime);
    assert!(seated(&runtime));
    runtime.world.resource_mut::<Input>().take[1] = true;
    runtime.step(DT);
    assert_eq!(holds(&runtime, 1), Some(2));
    assert!(!seated(&runtime));
    let off = runtime.world.resource::<Player>().pos;
    for _ in 0..30 {
        runtime.step(DT);
        let pos = runtime.world.resource::<Player>().pos;
        assert!(close(pos, off), "{pos:?} {off:?}");
    }
    sit(&mut runtime);
    assert!(!seated(&runtime));
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), None);
    sit(&mut runtime);
    assert!(seated(&runtime));
}

#[test]
fn a_bare_hand_takes_carries_and_uses() {
    let mut runtime = desk("");
    runtime.add_headset(Vr::default());
    let grips = [[-0.25, 1.4, -0.35], [0.0, 1.4, -0.35]];
    // Both controllers silent beside the right hand's joints: each finger's joints turned about -X by these degrees.
    let mut hand = |index: f32, others: f32| {
        let mut joints = [posef([0.0; 3]); 26];
        for (base, bend) in [(6, index), (11, others), (16, others), (21, others)] {
            for k in 1..4 {
                let (s, c) = (-bend.to_radians() * k as f32 / 2.0).sin_cos();
                let o = &mut joints[base + k].orientation;
                (o.x, o.w) = (s, c);
            }
        }
        // The wrist where the grips put it, and the thumb's tip away from the index finger's.
        joints[1] = civbb_client::hands::wrist(&posef(grips[1]), true);
        joints[5] = posef([0.1, 0.0, 0.0]);
        runtime.world.insert_resource(HeadsetPoses(Poses {
            head: Some(posef([0.0, 1.6, 0.0])),
            grips: grips.map(|g| Some(posef(g))),
            aims: grips.map(|g| Some(posef(g))),
            hands: [None, Some(joints)],
            fingers: [None, Some(Fingers::default())],
            ..Poses::default()
        }));
        settle(&mut runtime);
        (holds(&runtime, 1), kinds(&runtime))
    };
    assert_eq!(hand(0.0, 0.0), (None, String::new()));
    // The fist takes; its own bent index finger uses nothing.
    assert_eq!(hand(80.0, 80.0), (Some(2), "1".into()));
    assert_eq!(hand(80.0, 80.0), (Some(2), "1".into()));
    assert_eq!(hand(0.0, 80.0), (Some(2), "1".into()));
    let used = hand(80.0, 80.0).1;
    assert_eq!(used, "13");
    assert_eq!(hand(80.0, 80.0).1, used);
    assert_eq!(hand(0.0, 80.0).1, "134");
    assert_eq!(hand(0.0, 0.0), (None, "1342".into()));
}

/// The fingers of hand `h` as they are, with the trigger at `trigger`.
fn pull(runtime: &mut Runtime, h: usize, trigger: f32) {
    let mut poses = runtime.world.resource::<HeadsetPoses>().0;
    let squeeze = poses.fingers[h].map_or(0.0, |f| f.squeeze);
    poses.fingers[h] = Some(Fingers {
        squeeze,
        trigger,
        ..Fingers::default()
    });
    runtime.world.insert_resource(HeadsetPoses(poses));
    settle(runtime);
}

#[test]
fn an_open_menu_takes_nothing_and_ends_a_use() {
    let cover = |runtime: &mut Runtime, covered| {
        runtime.world.resource_mut::<ExpressionMenu>().covered = covered;
        settle(runtime);
    };
    let mut runtime = desk("");
    cover(&mut runtime, true);
    assert_eq!(rings(&runtime), 0);
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), None);
    cover(&mut runtime, false);
    key(&mut runtime, 1);
    code(&mut runtime, 323, true);
    cover(&mut runtime, true);
    assert_eq!((holds(&runtime, 1), kinds(&runtime)), (Some(2), "134".into()));
    cover(&mut runtime, false);
    assert_eq!(kinds(&runtime), "134");
    cover(&mut runtime, true);
    key(&mut runtime, 1);
    assert_eq!((holds(&runtime, 1), kinds(&runtime)), (None, "1342".into()));

    let mut runtime = desk("");
    runtime.add_headset(Vr::default());
    let grips = [[-0.25, 1.4, -0.35], [0.0, 1.4, -0.35]];
    vr(&mut runtime, grips, [false; 2], 0.0);
    vr(&mut runtime, grips, [false, true], 0.0);
    assert_eq!(holds(&runtime, 1), Some(2));
    cover(&mut runtime, true);
    vr(&mut runtime, grips, [false; 2], 0.0);
    assert_eq!(holds(&runtime, 1), None);
}

#[test]
fn a_full_hands_trigger_presses_nothing() {
    // A second board, no pickup, behind the first.
    let mut document = document(&[([0.0, 1.4, 1.5], 0), ([0.0, 1.4, 2.5], 0)], &[]);
    board(&mut document, 2, [-0.1, -0.6], [0.1, 0.6]);
    board(&mut document, 3, [-0.5, -0.6], [0.5, 0.6]);
    scripted(&mut document, &[2], Vec::new());
    // Logs each event's number only: the second board has no pickup's properties to read.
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
    vr(&mut runtime, grips, [false, true], 0.0);
    assert_eq!(holds(&runtime, 1), Some(2));
    pull(&mut runtime, 1, 1.0);
    assert_eq!(kinds(&runtime), "13", "{:?}", events(&runtime));
    pull(&mut runtime, 1, 0.0);
    pull(&mut runtime, 0, 1.0);
    assert_eq!(kinds(&runtime), "1340", "{:?}", events(&runtime));
}

#[test]
fn who_sits_can_take() {
    let mut document = document(&[([0.0, 1.4, 1.5], 0), ([0.0, 0.0, 0.3], 0), ([1.0, 0.0, 0.3], 0)], &[]);
    board(&mut document, 2, [-0.1, -0.6], [0.1, 0.6]);
    scripted(&mut document, &[2], Vec::new());
    let Role::World(world) = &mut document.role else {
        unreachable!("a world")
    };
    world.stations = vec![Station {
        seat: 3,
        exit: 4,
        seated: false,
    }];
    let mut runtime = player(document, watching(""), Limits::default());
    let seated = |r: &Runtime| r.world.resource::<Player>().station.is_some();
    let interact = |r: &mut Runtime| {
        r.world.resource_mut::<Input>().interact = true;
        settle(r);
    };
    interact(&mut runtime);
    assert!(seated(&runtime));
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), Some(2));
    assert!(seated(&runtime));
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), None);
    assert!(seated(&runtime));
    interact(&mut runtime);
    assert!(!seated(&runtime));
}

#[test]
fn what_is_held_stays_held() {
    // H makes it no longer pickupable.
    let update = r#"(if (i32.and (call $key (i32.const 104)) (i32.const 2)) (then
        (call $set_number (i32.const 3) (i32.const 19) (f32.const 0))))"#;
    let mut runtime = desk(update);
    key(&mut runtime, 1);
    code(&mut runtime, 104, true);
    assert_eq!(holds(&runtime, 1), Some(2));
    key(&mut runtime, 1);
    key(&mut runtime, 1);
    assert_eq!((holds(&runtime, 1), kinds(&runtime)), (None, "12".into()));

    let mut runtime = desk("");
    key(&mut runtime, 1);
    runtime.world.resource_mut::<Player>().view = View::Orbit;
    settle(&mut runtime);
    assert_eq!(holds(&runtime, 1), Some(2));
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), None);

    // Another avatar.
    let mut runtime = desk("");
    key(&mut runtime, 1);
    let offset = from_wrist(&runtime);
    let new = runtime.spawn_package(&lean(), 1, true, Pose::IDENTITY);
    let old = runtime.world.resource_mut::<Player>().island.replace(new);
    runtime.despawn(old.expect("an avatar"));
    runtime.world.resource_mut::<Input>().forward = 1.0;
    runtime.step(DT);
    assert_eq!(holds(&runtime, 1), Some(2));
    assert!(
        close(from_wrist(&runtime), offset),
        "{:?} {offset:?}",
        from_wrist(&runtime)
    );
}

#[test]
fn the_test_worlds_remote_stops_the_turntable_from_the_hand() {
    let mut runtime = Runtime::default();
    runtime.add_world(&civbb_client::scripts::test_world(None));
    runtime.add_player();
    runtime.add_menu();
    runtime.add_toys(None);
    runtime.extract_to_snapshot();
    let avatar = runtime.spawn_package(&lean(), 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(avatar);
    until(&mut [&mut runtime], "the scripts are ready", |r| {
        r[0].world.resource::<Scripts>().ready()
    });
    let [x, y, z] = civbb_corpus::REMOTE_AT;
    // Down from the avatar's viewpoint to the top of the remote.
    let eyes = lean().avatar.avatar().expect("an avatar").viewpoint[1];
    let mut player = runtime.world.resource_mut::<Player>();
    (player.view, player.pitch) = (View::First, (y + 0.02 - eyes).atan2(0.8));
    put(&mut runtime, [x, 0.0, z - 0.8], 0.0);
    assert_eq!(rings(&runtime), 1);
    // Node 3 is the turntable: where its own +Z points.
    let turned = |r: &Runtime| {
        let at = r.islands()[0].matrix(3);
        [at[8], at[10]]
    };
    let turns = |runtime: &mut Runtime| {
        let before = turned(runtime);
        settle(runtime);
        before != turned(runtime)
    };
    let lay = at(&runtime, 6);
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), Some(6));
    assert!(turns(&mut runtime));
    code(&mut runtime, 323, true);
    code(&mut runtime, 323, false);
    assert!(!turns(&mut runtime));
    code(&mut runtime, 323, true);
    code(&mut runtime, 323, false);
    assert!(turns(&mut runtime));
    key(&mut runtime, 1);
    assert_eq!(holds(&runtime, 1), None);
    let left = at(&runtime, 6);
    assert!(length(sub(left, lay)) > 0.1, "{left:?} {lay:?}");
    runtime.world.resource_mut::<Player>().yaw = 1.0;
    settle(&mut runtime);
    assert!(close(at(&runtime, 6), left));
}
