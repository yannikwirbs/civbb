//! Pressing what a world's script can be pressed (ADR 0293).

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use civbb_client::controls::Controls;
use civbb_client::extract::Camera;
use civbb_client::frame::Runtime;
use civbb_client::menu::{ExpressionMenu, Overlay};
use civbb_client::package::{Module, Package};
use civbb_client::player::{FloorPose, Input, Player, View};
use civbb_client::scripts::Scripts;
use civbb_client::vr::{Haptics, HeadsetPoses, Vr};
use civbb_core::math::Pose;
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::math::{Transform, Vec3};
use civbb_format::world::{Station, World};
use civbb_format::{Document, Role};
use civbb_script_host::{Limits, MODULE, interface};
use civbb_xr::{Fingers, Poses, xr};

const DT: f32 = 0.1;

/// The import of one host function, typed as the host writes it, under `$name`.
pub(crate) fn import(name: &str) -> String {
    let api = interface();
    let line = api.lines().find(|l| l.split('(').next() == Some(name));
    let line = line.unwrap_or_else(|| panic!("no import {name}"));
    let (params, results) = line[name.len()..].split_once(" -> ").expect("a signature");
    let types = |list: &str| list.trim_matches(['(', ')']).replace(',', "");
    format!(
        r#"(import "{MODULE}" "{name}" (func ${name} (param {}) (result {})))"#,
        types(params),
        types(results)
    )
}

pub(crate) fn module(imports: &[&str], body: &str) -> Vec<u8> {
    let imports: String = imports.iter().map(|n| import(n)).collect();
    let text = format!(r#"(module {imports} (memory (export "memory") 1) {body})"#);
    wat::parse_str(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// A module whose objects `wanted` (handles) have an `Interact`. It shows on the object of handle 2 what it got: one to
/// the side for each event, and up to the handle of the object of the last one. `update` is what else a frame does.
pub(crate) fn counting(wanted: &[u32], update: &str) -> Vec<u8> {
    let wants = (wanted.iter()).fold("(i32.const 0)".to_owned(), |all, h| {
        format!("(i32.or {all} (i32.eq (local.get $o) (i32.const {h})))")
    });
    module(
        &["key", "set_active", "set_local_position"],
        &format!(
            r#"(global $n (mut f32) (f32.const 0)) (global $last (mut f32) (f32.const 0))
            (func (export "wants") (param $o i32) (result i32) {wants})
            (func (export "event") (param $e i32) (param $o i32)
              (if (i32.eqz (local.get $e)) (then
                (global.set $n (f32.add (global.get $n) (f32.const 1)))
                (global.set $last (f32.convert_i32_u (local.get $o))))))
            (func (export "update")
              (call $set_local_position (i32.const 2) (global.get $n) (global.get $last) (f32.const 0))
              {update})"#
        ),
    )
}

/// A wall 2 m wide and 3 m high across the way, on its node.
const WALL: [Vec3; 4] = [[-1.0, 0.0, 0.0], [-1.0, 3.0, 0.0], [1.0, 3.0, 0.0], [1.0, 0.0, 0.0]];

/// The corpus world's ground; node 1 is the marker of [`counting`], `nodes` follow from node 2, each with where it is
/// and its parent, and a [`WALL`] on each of `walls`.
pub(crate) fn document(nodes: &[(Vec3, u32)], walls: &[u32]) -> Document {
    let mut document = civbb_corpus::world();
    let mut all = vec![document.hierarchy.nodes[0].clone()];
    let node = |&(translation, parent): &(Vec3, u32)| Node {
        name: "node".into(),
        parent: Some(parent),
        rest: Transform {
            translation,
            ..Transform::IDENTITY
        },
        active: true,
    };
    all.push(node(&([0.0; 3], 0)));
    all.extend(nodes.iter().map(node));
    document.hierarchy = Hierarchy { nodes: all };
    document.meshes.truncate(1);
    for &on in walls {
        let mut wall = document.meshes[0].clone();
        wall.node = on;
        wall.positions = WALL.to_vec();
        document.meshes.push(wall);
    }
    document.role = Role::World(World::default());
    document
}

/// A desktop player at the origin of `document`, looking along +Z, with the scripts ready.
pub(crate) fn runtime(document: Document, wasm: Vec<u8>, limits: Limits) -> Runtime {
    let module = Module {
        bytes: wasm,
        cache: None,
        limits,
    };
    let mut runtime = Runtime::default();
    runtime.add_world(&Package::scripted(document, Vec::new(), module));
    runtime.add_player();
    runtime.add_menu();
    runtime.world.resource_mut::<Player>().view = View::First;
    until(&mut runtime, |r| r.world.resource::<Scripts>().ready());
    settle(&mut runtime);
    runtime
}

/// The button: node 2, a wall 1.5 m ahead.
pub(crate) fn button(update: &str) -> Runtime {
    let document = document(&[([0.0, 0.0, 1.5], 0)], &[2]);
    runtime(document, counting(&[3], update), Limits::default())
}

pub(crate) fn until(runtime: &mut Runtime, mut done: impl FnMut(&Runtime) -> bool) {
    let start = Instant::now();
    runtime.step(DT);
    while !done(runtime) {
        let why = runtime.world.resource::<Scripts>().trouble();
        assert!(start.elapsed() < Duration::from_secs(20), "not in time: {why:?}");
        runtime.step(DT);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Steps until the scripts have answered for every frame that could have carried something.
pub(crate) fn settle(runtime: &mut Runtime) {
    for _ in 0..10 {
        runtime.step(DT);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// How many events the module got, and the handle of the last one's object.
pub(crate) fn got(runtime: &Runtime) -> [f32; 2] {
    let at = runtime.islands()[0].matrix(1);
    [-at[12], at[13]]
}

/// The rings shown.
pub(crate) fn rings(runtime: &Runtime) -> Vec<Vec3> {
    let overlay = runtime.world.resource::<Overlay>();
    overlay.presses.iter().map(|m| m.at).collect()
}

/// Pushes E and waits for all of it to have its effect.
fn use_key(runtime: &mut Runtime) {
    runtime.world.resource_mut::<Input>().interact = true;
    settle(runtime);
}

pub(crate) fn put(runtime: &mut Runtime, pos: Vec3, yaw: f32) {
    let mut player = runtime.world.resource_mut::<Player>();
    (player.pos, player.yaw) = (pos, yaw);
    settle(runtime);
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-2)
}

#[test]
fn looking_at_a_button_rings_it_and_e_presses_it_once() {
    let mut runtime = button("");
    let [at] = rings(&runtime)[..] else {
        panic!("{:?}", rings(&runtime));
    };
    assert!(close(at, [0.0, 1.5, 1.5]), "{at:?}");
    assert_eq!(got(&runtime), [0.0, 0.0]);
    // Given with this frame, shown with the next.
    runtime.world.resource_mut::<Input>().interact = true;
    runtime.step(DT);
    assert_eq!(got(&runtime), [0.0, 0.0]);
    std::thread::sleep(Duration::from_millis(100));
    runtime.step(DT);
    assert_eq!(got(&runtime), [1.0, 3.0]);
    settle(&mut runtime);
    assert_eq!(got(&runtime), [1.0, 3.0]);
    for (pos, yaw) in [([0.0; 3], PI), ([0.0, 0.0, -2.0], 0.0)] {
        put(&mut runtime, pos, yaw);
        assert_eq!(rings(&runtime), [] as [Vec3; 0], "{pos:?} {yaw}");
        use_key(&mut runtime);
        assert_eq!(got(&runtime), [1.0, 3.0], "{pos:?} {yaw}");
    }
    // Behind a wall that has no script.
    let hidden = document(&[([0.0, 0.0, 1.5], 0), ([0.0, 0.0, 1.0], 0)], &[2, 3]);
    let mut runtime = self::runtime(hidden, counting(&[3], ""), Limits::default());
    assert_eq!(rings(&runtime), [] as [Vec3; 0]);
    use_key(&mut runtime);
    assert_eq!(got(&runtime), [0.0, 0.0]);
}

#[test]
fn who_looks_aside_presses_what_is_looked_at() {
    let mut runtime = button("");
    put(&mut runtime, [0.0, 0.0, -0.5], PI / 2.0);
    runtime.world.resource_mut::<Player>().floor_pose = Some(FloorPose::Sitting);
    settle(&mut runtime);
    assert_eq!(rings(&runtime), [] as [Vec3; 0], "the body does not face it");
    runtime.world.resource_mut::<Input>().look = [-PI / 2.0, 0.0];
    settle(&mut runtime);
    assert!(runtime.world.resource::<Player>().floor_pose.is_some());
    assert_eq!(rings(&runtime).len(), 1);
    use_key(&mut runtime);
    assert_eq!(got(&runtime), [1.0, 3.0]);
}

#[test]
fn looking_aside_the_ray_starts_at_the_cameras_eye() {
    let package = crate::looking::sitter();
    let ahead = package.avatar.avatar().expect("an avatar").viewpoint[2];
    assert!(ahead > 0.02, "{ahead}");
    let mut runtime = button("");
    let e = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    put(&mut runtime, [0.0; 3], PI / 2.0);
    runtime.world.resource_mut::<Input>().pose = true;
    settle(&mut runtime);
    runtime.world.resource_mut::<Input>().look = [-PI / 2.0, 0.0];
    for _ in 0..5 {
        settle(&mut runtime);
    }
    // The button's edge is at -1: the camera looks at it from just inside, then from just outside.
    for (inside, want) in [(ahead / 2.0, 1), (-ahead / 2.0, 0)] {
        let eye = runtime.world.resource::<Camera>().eye[0];
        runtime.world.resource_mut::<Player>().pos[0] += -1.0 + inside - eye;
        settle(&mut runtime);
        assert_eq!(rings(&runtime).len(), want, "{inside}");
    }
}

#[test]
fn a_buttons_mesh_may_lie_below_it() {
    let below = document(&[([0.0, 0.0, 1.0], 0), ([0.0, 0.0, 0.5], 2)], &[3]);
    let mut runtime = runtime(below, counting(&[3], ""), Limits::default());
    let [at] = rings(&runtime)[..] else {
        panic!("{:?}", rings(&runtime));
    };
    assert!(close(at, [0.0, 1.5, 1.5]), "{at:?}");
    use_key(&mut runtime);
    assert_eq!(got(&runtime), [1.0, 3.0]);
}

#[test]
fn a_station_is_sat_in_only_when_nothing_is_looked_at() {
    let mut document = document(&[([0.0, 0.0, 1.5], 0), ([0.0, 0.4, 0.5], 0), ([0.0; 3], 0)], &[2]);
    let station = Station {
        seat: 3,
        exit: 4,
        seated: true,
    };
    document.role = Role::World(World {
        stations: vec![station],
        ..World::default()
    });
    let mut runtime = runtime(document, counting(&[3], ""), Limits::default());
    let seated = |r: &Runtime| r.world.resource::<Player>().station.is_some();
    use_key(&mut runtime);
    assert!(!seated(&runtime));
    assert_eq!(got(&runtime), [1.0, 3.0]);
    put(&mut runtime, [0.0; 3], PI);
    use_key(&mut runtime);
    assert!(seated(&runtime));
    // In the seat, looking back at the button, E gets up and presses nothing.
    runtime.world.resource_mut::<Player>().yaw = 0.0;
    settle(&mut runtime);
    assert_eq!(rings(&runtime), [] as [Vec3; 0]);
    use_key(&mut runtime);
    assert!(!seated(&runtime));
    assert_eq!(got(&runtime), [1.0, 3.0]);
}

pub(crate) fn posef([x, y, z]: Vec3) -> xr::Posef {
    xr::Posef {
        orientation: xr::Quaternionf {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        position: xr::Vector3f { x, y, z },
    }
}

/// The headset at the origin of the play space, the hand `h` pointing ahead or, with `aside`, past the button.
fn hand(runtime: &mut Runtime, h: usize, aside: bool, trigger: f32) -> [Option<civbb_xr::Pulse>; 2] {
    let fingers = Fingers {
        trigger,
        ..Fingers::default()
    };
    let mut poses = Poses {
        head: Some(posef([0.0, 1.6, 0.0])),
        ..Poses::default()
    };
    let x = if aside { 3.0 } else { 0.0 };
    poses.aims[h] = Some(posef([x, 1.2, -0.3]));
    poses.fingers[h] = Some(fingers);
    runtime.world.insert_resource(HeadsetPoses(poses));
    runtime.step(DT);
    let pulses = std::mem::take(&mut runtime.world.resource_mut::<Haptics>().0);
    settle(runtime);
    pulses
}

#[test]
fn a_hand_presses_with_its_trigger() {
    let mut runtime = button("");
    runtime.add_headset(Vr::default());
    for (h, before) in [(0, 0.0), (1, 1.0)] {
        hand(&mut runtime, h, false, 0.0);
        assert_eq!(rings(&runtime).len(), 1, "hand {h}");
        assert!(runtime.world.resource::<Camera>().stage.is_some());
        let pulses = hand(&mut runtime, h, false, 0.6);
        assert!(pulses[h].is_some() && pulses[1 - h].is_none(), "{pulses:?}");
        assert_eq!(got(&runtime), [before + 1.0, 3.0]);
        // Held, and let go only so far: no other pull.
        for trigger in [1.0, 0.4, 1.0] {
            assert_eq!(hand(&mut runtime, h, false, trigger), [None; 2]);
        }
        assert_eq!(got(&runtime), [before + 1.0, 3.0]);
        hand(&mut runtime, h, false, 0.0);
    }
    hand(&mut runtime, 1, true, 0.0);
    assert_eq!(rings(&runtime), [] as [Vec3; 0]);
    assert_eq!(hand(&mut runtime, 1, true, 1.0), [None; 2]);
    assert_eq!(got(&runtime), [2.0, 3.0]);
    // What the headset has for sitting down presses nothing.
    hand(&mut runtime, 1, false, 0.0);
    use_key(&mut runtime);
    assert_eq!(got(&runtime), [2.0, 3.0]);
}

#[test]
fn a_bare_hand_presses_by_pinching() {
    let mut runtime = button("");
    runtime.add_headset(Vr::default());
    // A right hand with open fingers, its thumb's tip `apart` metres from the index finger's, and no controller.
    let mut pinch = |apart: f32, aside: bool| {
        let mut joints = [posef([0.0; 3]); 26];
        joints[10] = posef([apart, 0.0, 0.0]);
        let mut poses = Poses {
            head: Some(posef([0.0, 1.6, 0.0])),
            ..Poses::default()
        };
        poses.aims[1] = Some(posef([if aside { 3.0 } else { 0.0 }, 1.2, -0.3]));
        poses.hands[1] = Some(joints);
        runtime.world.insert_resource(HeadsetPoses(poses));
        runtime.step(DT);
        settle(&mut runtime);
        got(&runtime)[0]
    };
    assert_eq!(pinch(0.1, false), 0.0);
    for (apart, presses) in [(0.01, 1.0), (0.01, 1.0), (0.03, 1.0), (0.1, 1.0), (0.01, 2.0)] {
        assert_eq!(pinch(apart, false), presses, "{apart}");
    }
    // At what it points at only.
    pinch(0.1, true);
    assert_eq!(pinch(0.01, true), 2.0);
}

#[test]
fn a_menu_keeps_presses() {
    let mut runtime = button("");
    let cover = |runtime: &mut Runtime, covered| {
        runtime.world.resource_mut::<ExpressionMenu>().covered = covered;
        settle(runtime);
    };
    cover(&mut runtime, true);
    assert_eq!(rings(&runtime), [] as [Vec3; 0]);
    use_key(&mut runtime);
    assert_eq!(got(&runtime), [0.0, 0.0]);
    cover(&mut runtime, false);
    assert_eq!(rings(&runtime).len(), 1);
    runtime.add_headset(Vr::default());
    cover(&mut runtime, true);
    hand(&mut runtime, 1, false, 1.0);
    cover(&mut runtime, false);
    hand(&mut runtime, 1, false, 1.0);
    assert_eq!(got(&runtime), [0.0, 0.0]);
    hand(&mut runtime, 1, false, 0.0);
    hand(&mut runtime, 1, false, 1.0);
    assert_eq!(got(&runtime), [1.0, 3.0]);
}

#[test]
fn a_world_without_wants_rings_nothing() {
    let document = document(&[([0.0, 0.0, 1.5], 0)], &[2]);
    let mut runtime = runtime(document, module(&[], r#"(func (export "update"))"#), Limits::default());
    assert_eq!(rings(&runtime), [] as [Vec3; 0]);
    // The key is left to whoever else wants it.
    use_key(&mut runtime);
    assert_eq!(runtime.world.resource::<Scripts>().trouble(), None);
}

#[test]
fn a_button_that_is_hidden_or_moved_is_pressed_where_it_is() {
    // The key 104 hides the button, 109 puts it 5 m along +x in Unity's axes, which is our -x.
    let update = r#"(call $set_active (i32.const 3) (i32.eqz (i32.and (call $key (i32.const 104)) (i32.const 1))))
        (if (i32.and (call $key (i32.const 109)) (i32.const 1)) (then
          (call $set_local_position (i32.const 3) (f32.const 5) (f32.const 0) (f32.const 1.5))))"#;
    let mut runtime = button(update);
    let key = |runtime: &mut Runtime, code, down| {
        runtime.world.resource_mut::<Controls>().set(code, down);
        settle(runtime);
    };
    key(&mut runtime, 104, true);
    assert_eq!(rings(&runtime), [] as [Vec3; 0]);
    use_key(&mut runtime);
    assert_eq!(got(&runtime), [0.0, 0.0]);
    key(&mut runtime, 104, false);
    key(&mut runtime, 109, true);
    assert_eq!(rings(&runtime), [] as [Vec3; 0]);
    put(&mut runtime, [-5.0, 0.0, 0.0], 0.0);
    let [at] = rings(&runtime)[..] else {
        panic!("{:?}", rings(&runtime));
    };
    assert!(close(at, [-5.0, 1.5, 1.5]), "{at:?}");
    use_key(&mut runtime);
    assert_eq!(got(&runtime), [1.0, 3.0]);
}

#[test]
fn a_module_that_is_slow_to_say_what_it_wants_does_not_hold_the_world_up() {
    // Some milliseconds for each of 3,000 objects, and every one of them can be pressed.
    let wasm = module(
        &[],
        r#"(func (export "wants") (param $o i32) (result i32) (local $i i32)
             (loop $on
               (local.set $i (i32.add (local.get $i) (i32.const 1)))
               (br_if $on (i32.lt_u (local.get $i) (i32.const 3000000))))
             (i32.const 1))
           (func (export "update"))"#,
    );
    let limits = Limits {
        update_fuel: u64::MAX / 2,
        update_time: Duration::from_secs(2),
        ..Limits::default()
    };
    let nodes = vec![([0.0; 3], 0); 3000];
    let start = Instant::now();
    let runtime = runtime(document(&nodes, &[]), wasm, limits);
    let took = start.elapsed();
    assert!(took < Duration::from_secs(6), "{took:?}");
    let scripts = runtime.world.resource::<Scripts>();
    assert_eq!(scripts.trouble(), None);
    assert!(scripts.pressable(1), "what was asked in time counts");
    assert!(!scripts.pressable(3001), "what was not, does not");
}

#[test]
fn the_test_worlds_button_stops_and_starts_its_turntable() {
    let mut runtime = Runtime::default();
    runtime.add_world(&civbb_client::scripts::test_world(None));
    runtime.add_player();
    runtime.add_menu();
    until(&mut runtime, |r| r.world.resource::<Scripts>().ready());
    let [x, _, z] = civbb_corpus::BUTTON_AT;
    let mut player = runtime.world.resource_mut::<Player>();
    (player.view, player.pitch) = (View::First, -0.6);
    put(&mut runtime, [x, 0.0, z - 1.3], 0.0);
    assert_eq!(rings(&runtime).len(), 1);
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
    assert!(turns(&mut runtime));
    use_key(&mut runtime);
    assert!(!turns(&mut runtime));
    use_key(&mut runtime);
    assert!(turns(&mut runtime));
}

/// The eye goes down with the body (ADR 0333), and what it then has in the middle of the picture is meant.
#[test]
fn what_is_in_the_middle_is_what_is_pressed() {
    let package = crate::looking::sitter();
    let viewpoint = package.avatar.avatar().expect("an avatar").viewpoint;
    let eye = viewpoint[1] + package.model.leans().crouching[1];
    // Its upper edge is a little above the crouched eye and below the standing one.
    let document = document(&[([0.0, eye + 0.05 - 3.0, 1.5], 0)], &[2]);
    let mut runtime = runtime(document, counting(&[3], ""), Limits::default());
    let e = runtime.spawn_package(&package, 0, true, civbb_core::math::Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
    settle(&mut runtime);
    assert!(rings(&runtime).is_empty(), "standing, one looks over it");
    runtime.world.resource_mut::<Input>().crouch = true;
    for _ in 0..5 {
        settle(&mut runtime);
    }
    let at = runtime.world.resource::<Camera>().eye;
    assert!((at[1] - eye).abs() < 0.01, "{at:?}");
    assert_eq!(rings(&runtime).len(), 1);
    let was = got(&runtime);
    use_key(&mut runtime);
    assert_ne!(got(&runtime), was);
}
