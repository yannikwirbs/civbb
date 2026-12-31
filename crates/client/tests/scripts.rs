//! A world's scripts in the client (ADR 0281).

use std::time::{Duration, Instant};

use civbb_client::controller::RADIUS;
use civbb_client::controls::Controls;
use civbb_client::extract::{Camera, Snapshot};
use civbb_client::frame::Runtime;
use civbb_client::menu::{ExpressionMenu, Overlay};
use civbb_client::package::{Handle, Module, Package};
use civbb_client::player::{Input, Player, View};
use civbb_client::scripts::{Scripts, test_world};
use civbb_client::vr::HeadsetPoses;
use civbb_core::math::{Pose, length, rotate, sub, transform_point};
use civbb_format::hierarchy::{Hierarchy, Node};
use civbb_format::math::{Transform, Vec3};
use civbb_format::world::World;
use civbb_format::{Document, Role};
use civbb_script_host::{Limits, MODULE, interface};
use civbb_xr::{Fingers, Poses};

pub(crate) const DT: f32 = 0.1;

/// The import of one host function, typed as the host writes it, under `$name`.
fn import(name: &str) -> String {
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

/// The corpus world's ground with `nodes` under its root, moved by `wasm` within `limits`.
pub(crate) fn world_of(nodes: Vec<Node>, wasm: Vec<u8>, limits: Limits) -> Handle {
    let mut document = civbb_corpus::world();
    let mut all = vec![document.hierarchy.nodes[0].clone()];
    all.extend(nodes);
    document.hierarchy = Hierarchy { nodes: all };
    document.meshes.truncate(1);
    document.role = Role::World(World::default());
    scripted(document, wasm, limits)
}

pub(crate) fn scripted(document: Document, wasm: Vec<u8>, limits: Limits) -> Handle {
    let module = Module {
        bytes: wasm,
        cache: None,
        limits,
    };
    Package::scripted(document, Vec::new(), module)
}

pub(crate) fn node(translation: Vec3, parent: u32) -> Node {
    Node {
        name: "node".into(),
        parent: Some(parent),
        rest: Transform {
            translation,
            ..Transform::IDENTITY
        },
        active: true,
    }
}

pub(crate) fn runtime(world: &Handle) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_world(world);
    runtime.add_player();
    runtime
}

pub(crate) fn scripts(runtime: &Runtime) -> &Scripts {
    runtime.world.resource::<Scripts>()
}

/// Steps `dt` seconds at a time until `done`, for several seconds at most.
pub(crate) fn until(runtime: &mut Runtime, dt: f32, mut done: impl FnMut(&Runtime) -> bool) {
    let start = Instant::now();
    // At least one step: an island stands nowhere before it.
    runtime.step(dt);
    while !done(runtime) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "not in time: {:?}",
            scripts(runtime).trouble()
        );
        runtime.step(dt);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Where `local`, a point of `node`, is in the world.
pub(crate) fn point(runtime: &Runtime, node: usize, local: Vec3) -> Vec3 {
    transform_point(&runtime.islands()[0].matrix(node as u32), local)
}

pub(crate) fn close(a: Vec3, b: Vec3) -> bool {
    a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-3)
}

#[test]
fn a_script_moves_its_object() {
    let world = test_world(None);
    let nodes = &world.avatar.hierarchy.nodes;
    // The first node after the test world's own three.
    let turntable = 3;
    let mut runtime = runtime(&world);
    until(&mut runtime, 0.0, |r| scripts(r).ready());
    for _ in 0..20 {
        runtime.step(DT);
        std::thread::sleep(Duration::from_millis(5));
    }
    // 45 degrees a second for 2 s. Unity turns a positive angle about +Y from +Z towards its +X, which is our -X.
    let ahead = |r: &Runtime| {
        let origin = point(r, turntable, [0.0; 3]);
        let tip = point(r, turntable, [0.0, 0.0, 1.0]);
        [tip[0] - origin[0], tip[1] - origin[1], tip[2] - origin[2]]
    };
    let angle = 90f32.to_radians();
    let expected = rotate([0.0, -(angle / 2.0).sin(), 0.0, (angle / 2.0).cos()], [0.0, 0.0, 1.0]);
    assert!(close(expected, [-1.0, 0.0, 0.0]), "{expected:?}");
    // What the scripts have not been given yet follows with the next frames.
    until(&mut runtime, 0.0, |r| close(ahead(r), expected));
    for _ in 0..20 {
        runtime.step(0.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(close(ahead(&runtime), expected), "{:?}", ahead(&runtime));
    assert!(close(point(&runtime, turntable, [0.0; 3]), civbb_corpus::TURNTABLE_AT));
    for (i, n) in nodes.iter().enumerate().take(turntable).skip(1) {
        assert!(close(point(&runtime, i, [0.0; 3]), n.rest.translation));
        assert!(close(point(&runtime, i, [1.0, 0.0, 0.0]), {
            let [x, y, z] = n.rest.translation;
            [x + 1.0, y, z]
        }));
    }
    assert_eq!(scripts(&runtime).trouble(), None);
}

#[test]
fn scripts_see_unitys_axes() {
    // Handles 2, 3 and 4 are nodes 1, 2 and 3. Node 2 is put at what node 1 shows, shifted, so a mirrored x shows in
    // where it lands; node 3 gets the quaternion node 1 has.
    let wasm = module(
        &[
            "local_position",
            "set_local_position",
            "local_rotation",
            "set_local_rotation",
        ],
        r#"(func (export "update") (local $x f32) (local $y f32) (local $z f32) (local $w f32)
             (call $local_position (i32.const 2))
             local.set $z local.set $y local.set $x
             (call $set_local_position (i32.const 3)
               (f32.add (local.get $x) (f32.const 10)) (local.get $y) (local.get $z))
             (call $local_rotation (i32.const 2))
             local.set $w local.set $z local.set $y local.set $x
             (call $set_local_rotation (i32.const 4) (local.get $x) (local.get $y) (local.get $z) (local.get $w))
             (call $set_local_position (i32.const 5) (f32.const 5) (f32.const 6) (f32.const 7))
             (call $set_local_rotation (i32.const 5)
               (f32.const 0.5) (f32.const 0.5) (f32.const 0.5) (f32.const 0.5)))"#,
    );
    let mut source = node([1.0, 2.0, 3.0], 0);
    source.rest.rotation = [0.5, -0.5, 0.5, 0.5];
    let nodes = vec![source.clone(), node([0.0; 3], 0), node([0.0; 3], 0), node([0.0; 3], 0)];
    let mut runtime = runtime(&world_of(nodes, wasm, Limits::default()));
    until(&mut runtime, DT, |r| close(point(r, 4, [0.0; 3]), [-5.0, 6.0, 7.0]));
    // It saw (-1, 2, 3), put (9, 2, 3) in Unity's axes.
    assert!(
        close(point(&runtime, 2, [0.0; 3]), [-9.0, 2.0, 3.0]),
        "{:?}",
        point(&runtime, 2, [0.0; 3])
    );
    let turned = |r: &Runtime, i: usize, q: [f32; 4]| {
        let origin = point(r, i, [0.0; 3]);
        for axis in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            let v = rotate(q, axis);
            let expected = [origin[0] + v[0], origin[1] + v[1], origin[2] + v[2]];
            assert!(close(point(r, i, axis), expected), "node {i}: {:?}", point(r, i, axis));
        }
    };
    turned(&runtime, 3, source.rest.rotation);
    turned(&runtime, 4, [0.5, -0.5, -0.5, 0.5]);
}

#[test]
fn a_script_switches_a_node_off() {
    let wasm = module(
        &["set_active"],
        r#"(func (export "update") (call $set_active (i32.const 2) (i32.const 0)))"#,
    );
    let mut document = civbb_corpus::world();
    document.role = Role::World(World::default());
    document.hierarchy.nodes = vec![
        document.hierarchy.nodes[0].clone(),
        node([0.0; 3], 0),
        node([0.0; 3], 1),
    ];
    document.meshes.truncate(3);
    document.meshes[1].node = 1;
    document.meshes[2].node = 2;
    let mut runtime = runtime(&scripted(document, wasm, Limits::default()));
    runtime.step(DT);
    assert_eq!(runtime.islands()[0].drawn(), [true; 3]);
    until(&mut runtime, DT, |r| r.islands()[0].drawn() == [true, false, false]);
}

#[test]
fn a_script_that_never_ends_holds_no_frame_up() {
    // Two seconds of looping before the host stops it: a frame that waited for it would show.
    let limits = Limits {
        update_fuel: u64::MAX / 2,
        update_time: Duration::from_secs(2),
        ..Limits::default()
    };
    let wasm = module(&[], r#"(func (export "update") (loop $on (br $on)))"#);
    let mut runtime = runtime(&world_of(Vec::new(), wasm, limits));
    until(&mut runtime, DT, |r| scripts(r).ready());
    let (start, mut longest, mut frames) = (Instant::now(), Duration::ZERO, 0);
    while scripts(&runtime).trouble().is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "it is never stopped");
        let frame = Instant::now();
        runtime.step(DT);
        longest = longest.max(frame.elapsed());
        frames += 1;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(start.elapsed() > Duration::from_secs(1), "it ran to its time limit");
    assert!(longest < Duration::from_secs(1), "a frame took {longest:?}");
    assert!(frames > 10, "{frames} frames while it ran");
    assert_eq!(scripts(&runtime).trouble(), Some("out of time"));
    assert_eq!(scripts(&runtime).note(), Some("scripts stopped"));
    assert_eq!(runtime.islands()[0].drawn(), [true]);
    let at = runtime.islands()[0].origin.pos;
    runtime.world.resource_mut::<Input>().forward = 1.0;
    for _ in 0..10 {
        runtime.step(DT);
    }
    assert_eq!(runtime.islands()[0].origin.pos, at, "the world stays");
    assert!(walked(&runtime) > 0.5, "the player walks: {}", walked(&runtime));
}

/// How far the player is from the origin.
fn walked(runtime: &Runtime) -> f32 {
    let [x, _, z] = runtime.world.resource::<Player>().pos;
    x.hypot(z)
}

#[test]
fn a_world_shows_before_its_scripts_are_ready() {
    let world = test_world(None);
    let mut shown = runtime(&world);
    shown.step(DT);
    assert_eq!(shown.islands()[0].drawn().len(), world.avatar.meshes.len());
    assert!(shown.islands()[0].drawn().iter().all(|&d| d));

    let garbage = world_of(vec![node([1.0, 0.0, 0.0], 0)], b"not wasm".to_vec(), Limits::default());
    let mut runtime = runtime(&garbage);
    runtime.step(DT);
    assert_eq!(runtime.islands()[0].drawn(), [true]);
    until(&mut runtime, DT, |r| scripts(r).trouble().is_some());
    assert_eq!(scripts(&runtime).note(), Some("scripts not loaded"));
    assert!(!scripts(&runtime).ready());
    for _ in 0..3 {
        runtime.step(DT);
    }
    assert_eq!(runtime.islands()[0].drawn(), [true]);
    assert!(close(point(&runtime, 1, [0.0; 3]), [1.0, 0.0, 0.0]));
}

#[test]
fn a_player_is_told_once_that_the_scripts_do_not_run() {
    let mut runtime = runtime(&world_of(Vec::new(), b"not wasm".to_vec(), Limits::default()));
    runtime.add_menu();
    runtime.extract_to_snapshot();
    // The menu has its glyphs with an avatar.
    let avatar = Package::new(civbb_corpus::generate(&civbb_corpus::lean()), Vec::new());
    let avatar = runtime.spawn_package(&avatar, 0, true, Pose::IDENTITY);
    let mut player = runtime.world.resource_mut::<Player>();
    (player.island, player.view) = (Some(avatar), View::First);
    /// The note, which the snapshot to draw has too.
    fn note(r: &Runtime) -> Option<&str> {
        fn of(overlay: &Overlay) -> Option<&str> {
            overlay.note.as_ref().map(|n| n.name())
        }
        let note = of(r.world.resource::<Overlay>());
        assert_eq!(of(&r.world.resource::<Snapshot>().overlay), note, "drawn");
        note
    }
    runtime.world.resource_mut::<ExpressionMenu>().covered = true;
    until(&mut runtime, 0.0, |r| scripts(r).trouble().is_some());
    runtime.step(20.0);
    assert_eq!(note(&runtime), None, "under the start screen");
    runtime.world.resource_mut::<ExpressionMenu>().covered = false;
    runtime.step(0.0);
    assert_eq!(note(&runtime), Some("World: scripts not loaded"));
    let eyes = runtime.world.resource::<Camera>().eye;
    let at = runtime.world.resource::<Overlay>().note.as_ref().expect("shown").at;
    let far = length(sub(at, eyes));
    assert!((1.4..1.7).contains(&far), "{far} m from the eyes");
    runtime.step(9.0);
    assert!(note(&runtime).is_some());
    runtime.step(2.0);
    runtime.step(DT);
    assert_eq!(note(&runtime), None, "said long enough");
}

/// A node that goes one to the side for each press of what `state` reads, and one up for each release.
fn counter(import: &str, data: &str, state: &str) -> Runtime {
    let body = format!(
        r#"{data} (func (export "update") (local $x f32) (local $y f32) (local $z f32) (local $s i32)
             (local.set $s {state})
             (call $local_position (i32.const 2))
             local.set $z local.set $y local.set $x
             (call $set_local_position (i32.const 2)
               (f32.add (local.get $x)
                 (f32.convert_i32_u (i32.ne (i32.and (local.get $s) (i32.const 2)) (i32.const 0))))
               (f32.add (local.get $y)
                 (f32.convert_i32_u (i32.ne (i32.and (local.get $s) (i32.const 4)) (i32.const 0))))
               (local.get $z)))"#
    );
    let wasm = module(&[import, "local_position", "set_local_position"], &body);
    let mut runtime = runtime(&world_of(vec![node([0.0; 3], 0)], wasm, Limits::default()));
    until(&mut runtime, DT, |r| scripts(r).ready());
    runtime
}

/// The presses and releases a [`counter`] has seen.
fn counts(runtime: &Runtime) -> [f32; 2] {
    let [x, y, _] = point(runtime, 1, [0.0; 3]);
    [-x, y]
}

pub(crate) fn press(runtime: &mut Runtime, code: i32, pressed: bool) {
    runtime.world.resource_mut::<Controls>().set(code, pressed);
}

/// Steps until the scripts have answered for every frame that could have carried something.
pub(crate) fn settle(runtime: &mut Runtime) {
    for _ in 0..20 {
        runtime.step(DT);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_held_key_moves_a_node() {
    let wasm = module(
        &["key", "local_position", "set_local_position"],
        r#"(func (export "update") (local $x f32) (local $y f32) (local $z f32)
             (if (i32.and (call $key (i32.const 119)) (i32.const 1)) (then
               (call $local_position (i32.const 2))
               local.set $z local.set $y local.set $x
               (call $set_local_position (i32.const 2)
                 (local.get $x) (f32.add (local.get $y) (f32.const 1)) (local.get $z)))))"#,
    );
    let mut runtime = runtime(&world_of(vec![node([0.0; 3], 0)], wasm, Limits::default()));
    until(&mut runtime, DT, |r| scripts(r).ready());
    let height = |r: &Runtime| point(r, 1, [0.0; 3])[1];
    settle(&mut runtime);
    assert_eq!(height(&runtime), 0.0);
    press(&mut runtime, 119, true);
    until(&mut runtime, DT, |r| height(r) > 3.0);
    press(&mut runtime, 119, false);
    settle(&mut runtime);
    let stays = height(&runtime);
    settle(&mut runtime);
    assert_eq!(height(&runtime), stays);
}

#[test]
fn each_press_is_down_exactly_once() {
    let mut runtime = counter("key", "", "(call $key (i32.const 101))");
    for i in 1..=8 {
        press(&mut runtime, 101, true);
        // The fifth is over before the next step.
        if i != 5 {
            runtime.step(DT);
            runtime.step(DT);
        }
        press(&mut runtime, 101, false);
        // No sleeping: most steps find the answer outstanding.
        let (start, seen) = (Instant::now(), [i as f32; 2]);
        while counts(&runtime) != seen {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "press {i}: {:?}",
                counts(&runtime)
            );
            runtime.step(DT);
        }
    }
    settle(&mut runtime);
    assert_eq!(counts(&runtime), [8.0; 2]);
}

#[test]
fn a_menu_keeps_the_keys() {
    let mut runtime = counter("key", "", "(call $key (i32.const 101))");
    runtime.add_menu();
    let cover = |runtime: &mut Runtime, covered| {
        runtime.world.resource_mut::<ExpressionMenu>().covered = covered;
        settle(runtime);
    };
    let key = |runtime: &mut Runtime, pressed| {
        press(runtime, 101, pressed);
        settle(runtime);
    };
    cover(&mut runtime, true);
    key(&mut runtime, true);
    key(&mut runtime, false);
    assert_eq!(counts(&runtime), [0.0, 0.0]);
    cover(&mut runtime, false);
    key(&mut runtime, true);
    assert_eq!(counts(&runtime), [1.0, 0.0]);
    cover(&mut runtime, true);
    assert_eq!(counts(&runtime), [1.0, 1.0]);
    cover(&mut runtime, false);
    assert_eq!(counts(&runtime), [1.0, 1.0]);
    key(&mut runtime, false);
    assert_eq!(counts(&runtime), [1.0, 1.0]);
    key(&mut runtime, true);
    assert_eq!(counts(&runtime), [2.0, 1.0]);
}

#[test]
fn a_controllers_trigger_is_fire1() {
    let mut runtime = counter(
        "button",
        r#"(data (i32.const 0) "F\00i\00r\00e\001\00")"#,
        "(call $button (i32.const 0) (i32.const 5))",
    );
    runtime.add_menu();
    let trigger = |runtime: &mut Runtime, trigger| {
        let fingers = Some(Fingers {
            trigger,
            ..Fingers::default()
        });
        runtime.world.insert_resource(HeadsetPoses(Poses {
            fingers: [None, fingers],
            ..Poses::default()
        }));
        settle(runtime);
    };
    let cover = |runtime: &mut Runtime, covered| {
        runtime.world.resource_mut::<ExpressionMenu>().covered = covered;
        settle(runtime);
    };
    trigger(&mut runtime, 0.2);
    assert_eq!(counts(&runtime), [0.0, 0.0]);
    trigger(&mut runtime, 1.0);
    assert_eq!(counts(&runtime), [1.0, 0.0]);
    cover(&mut runtime, true);
    cover(&mut runtime, false);
    trigger(&mut runtime, 1.0);
    assert_eq!(counts(&runtime), [1.0, 1.0]);
}

/// The corpus world's ground, and the quad `corners` on the last of a chain of nodes under its root, moved by `wasm`; the
/// first of the chain is `active` at rest.
fn world_with_quad(nodes: &[Vec3], active: bool, corners: [Vec3; 4], wasm: Vec<u8>) -> Runtime {
    let mut document = civbb_corpus::world();
    let mut all = vec![document.hierarchy.nodes[0].clone()];
    all.extend(nodes.iter().zip(0..).map(|(&at, parent)| node(at, parent)));
    all[1].active = active;
    document.hierarchy = Hierarchy { nodes: all };
    document.meshes.truncate(1);
    let mut quad = document.meshes[0].clone();
    quad.node = nodes.len() as u32;
    quad.positions = corners.to_vec();
    document.meshes.push(quad);
    document.role = Role::World(World::default());
    let mut runtime = runtime(&scripted(document, wasm, Limits::default()));
    until(&mut runtime, DT, |r| scripts(r).ready());
    runtime
}

/// A wall across the way, 1.5 m ahead, on a node below the one a script has as handle 2.
fn walled(import_: &str, body: &str) -> Runtime {
    let wasm = module(&["key", import_], &format!(r#"(func (export "update") {body})"#));
    world_with_quad(&[[0.0; 3], [0.0, 0.0, 1.5]], true, WALL, wasm)
}

pub(crate) const WALL: [Vec3; 4] = [[-1.0, 0.0, 0.0], [-1.0, 3.0, 0.0], [1.0, 3.0, 0.0], [1.0, 0.0, 0.0]];

/// A floor on a node below the one a script has as handle 2, `height` up.
fn floored(height: f32, imports: &[&str], body: &str) -> Runtime {
    let wasm = module(imports, body);
    let corners = [[-2.0, 0.0, -2.0], [-2.0, 0.0, 2.0], [2.0, 0.0, 2.0], [2.0, 0.0, -2.0]];
    world_with_quad(&[[0.0; 3], [0.0, height, 0.0]], true, corners, wasm)
}

/// Hides handle 2 while the E key is held.
const HIDE: &str = r#"(call $set_active (i32.const 2)
    (i32.eqz (i32.and (call $key (i32.const 101)) (i32.const 1))))"#;

fn player(runtime: &Runtime) -> Player {
    *runtime.world.resource::<Player>()
}

/// Walks forward for 3 s from the origin.
pub(crate) fn walk_on(runtime: &mut Runtime) -> f32 {
    runtime.world.resource_mut::<Player>().pos = [0.0; 3];
    runtime.world.resource_mut::<Input>().forward = 1.0;
    for _ in 0..30 {
        runtime.step(DT);
    }
    runtime.world.resource_mut::<Input>().forward = 0.0;
    player(runtime).pos[2]
}

/// How far the player gets held by the wall.
pub(crate) const HELD: f32 = 1.5 - RADIUS;

#[test]
fn a_player_walks_through_a_door_that_a_script_opens() {
    let open = r#"(if (i32.and (call $key (i32.const 101)) (i32.const 1)) (then
        (call $set_local_position (i32.const 2) (f32.const 5) (f32.const 0) (f32.const 0))))"#;
    let mut runtime = walled("set_local_position", open);
    let z = walk_on(&mut runtime);
    assert!((z - HELD).abs() < 1e-2, "{z}");
    press(&mut runtime, 101, true);
    until(&mut runtime, DT, |r| point(r, 2, [0.0; 3])[0].abs() > 4.0);
    let z = walk_on(&mut runtime);
    assert!(z > 2.5, "{z}");
}

#[test]
fn a_hidden_floor_is_fallen_through() {
    let body = format!(r#"(func (export "update") {HIDE})"#);
    let mut runtime = floored(1.0, &["key", "set_active"], &body);
    runtime.world.resource_mut::<Player>().pos = [0.0, 1.0, 0.0];
    settle(&mut runtime);
    assert!((player(&runtime).pos[1] - 1.0).abs() < 1e-3, "{:?}", player(&runtime));
    press(&mut runtime, 101, true);
    until(&mut runtime, DT, |r| player(r).pos[1].abs() < 1e-3);
}

#[test]
fn a_node_shown_again_blocks_again() {
    let mut runtime = walled("set_active", HIDE);
    press(&mut runtime, 101, true);
    until(&mut runtime, DT, |r| !r.islands()[0].active()[2]);
    let z = walk_on(&mut runtime);
    assert!(z > 2.5, "{z}");
    press(&mut runtime, 101, false);
    until(&mut runtime, DT, |r| r.islands()[0].active()[2]);
    let z = walk_on(&mut runtime);
    assert!((z - HELD).abs() < 1e-2, "{z}");
}

#[test]
fn a_wall_that_is_off_from_the_start_blocks_once_a_script_shows_it() {
    let show = r#"(func (export "update") (if (i32.and (call $key (i32.const 101)) (i32.const 1)) (then
        (call $set_active (i32.const 2) (i32.const 1)))))"#;
    let wasm = module(&["key", "set_active"], show);
    let mut runtime = world_with_quad(&[[0.0; 3], [0.0, 0.0, 1.5]], false, WALL, wasm);
    let z = walk_on(&mut runtime);
    assert!(z > 2.5, "{z}");
    press(&mut runtime, 101, true);
    until(&mut runtime, DT, |r| r.islands()[0].active()[2]);
    let z = walk_on(&mut runtime);
    assert!((z - HELD).abs() < 1e-2, "{z}");
}

#[test]
fn a_lift_carries_the_player_up_and_down() {
    // 1 m/s up to 1.5 m and down again. A frame that waited long counts as 0.1 s, under the step a player is let down.
    let body = r#"(global $t (mut f32) (f32.const 0))
        (func (export "update")
          (global.set $t (f32.add (global.get $t) (f32.min (call $time_delta) (f32.const 0.1))))
          (call $set_local_position (i32.const 2) (f32.const 0)
            (f32.max (f32.const 0) (f32.min (global.get $t) (f32.sub (f32.const 3) (global.get $t))))
            (f32.const 0)))"#;
    let mut runtime = floored(0.0, &["time_delta", "set_local_position"], body);
    let height = |r: &Runtime| point(r, 2, [0.0; 3])[1];
    let (start, mut top) = (Instant::now(), 0.0f32);
    while top < 1.4 || height(&runtime) > 0.0 {
        assert!(start.elapsed() < Duration::from_secs(20), "not in time: {top}");
        // The player moves before the island does: on what it showed last.
        let floor = height(&runtime);
        runtime.step(1.0 / 60.0);
        let p = player(&runtime);
        assert!(p.grounded && (p.pos[1] - floor).abs() < 0.02, "{floor}: {p:?}");
        top = top.max(floor);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(top <= 1.5 + 1e-3, "{top}");
}
