//! Worlds (ADR 0284) from a model and a settings file through `civbb build --world` to what the client loads and runs, and
//! what is refused on the way.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use civbb_client::frame::Runtime;
use civbb_client::package::{load_avatar, load_item, load_world};
use civbb_client::scripts::Scripts;
use civbb_core::math::transform_point;
use civbb_corpus::gltf::{to_glb, to_source_glb};
use civbb_format::hierarchy::Node;
use civbb_format::math::Transform;
use civbb_format::world::{EyeHeights, Rules, Station};
use civbb_format::{Document, Package};

use crate::cli::{civbb, scratch, stdout};

pub(crate) fn build(dir: &Path, model: &str, settings: &str) -> std::process::Output {
    civbb(dir, &["build", model, "--world", settings, "--key", "host.key"])
}

pub(crate) fn error(dir: &Path, model: &str, settings: &str) -> String {
    std::fs::write(dir.join("w.toml"), settings).unwrap();
    let o = build(dir, model, "w.toml");
    assert_eq!(o.status.code(), Some(1), "{settings}: {o:?}");
    String::from_utf8_lossy(&o.stderr).into_owned()
}

pub(crate) fn keys(dir: &Path) -> PathBuf {
    stdout(&civbb(dir, &["keygen", "host.key"]));
    dir.join("host.key.pub")
}

fn node(name: &str, parent: u32) -> Node {
    Node {
        name: name.into(),
        parent: Some(parent),
        rest: Transform::IDENTITY,
        active: true,
    }
}

/// The corpus world as a glTF file can hold it: a node of its own for every mesh, after the world's own nodes, whose
/// numbers the module knows.
pub(crate) fn model() -> Document {
    let mut world = civbb_corpus::scripted();
    for m in world.meshes.iter_mut().filter(|m| m.node == 0) {
        m.node = world.hierarchy.nodes.len() as u32;
        world.hierarchy.nodes.push(node(&m.name, 0));
    }
    let wall = world.hierarchy.nodes.iter_mut().find(|n| n.name == "Wall").unwrap();
    wall.active = false;
    world
}

const SETTINGS: &str = r#"
name = "Turning world"
scripts = "turntable.wasm"
spawn = "Seat"
[rules]
flight = true
eye_height = [0.5, 2.0]
[[stations]]
seat = "Seat"
exit = 2
"#;

/// Steps until `done`, for several seconds at most.
fn until(runtime: &mut Runtime, mut done: impl FnMut(&Runtime) -> bool) {
    let start = Instant::now();
    runtime.step(0.1);
    while !done(runtime) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "not in time: {:?}",
            runtime.world.resource::<Scripts>().trouble()
        );
        runtime.step(0.1);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn close(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
}

#[test]
fn the_test_world_goes_through_the_compiler() {
    let dir = scratch("world");
    let keys = keys(&dir);
    let source = model();
    std::fs::write(dir.join("world.glb"), to_source_glb(&source)).unwrap();
    std::fs::write(dir.join("turntable.wasm"), civbb_corpus::TURNTABLE).unwrap();
    std::fs::write(dir.join("world.toml"), SETTINGS).unwrap();
    stdout(&build(&dir, "world.glb", "world.toml"));
    let checked = stdout(&civbb(&dir, &["validate", "world.civpkg", "--key", "host.key"]));
    assert!(checked.contains("world valid"), "{checked}");

    let path = dir.join("world.civpkg");
    let world = load_world(&path, &keys, None).unwrap();
    let (id, _) = Package::peek(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(world.content.unwrap().0, id.0);
    let document = &world.avatar;
    assert_eq!(document.name, "Turning world");
    let (nodes, of_source) = (&document.hierarchy.nodes, &source.hierarchy.nodes);
    assert_eq!(nodes.len(), of_source.len());
    for (n, s) in nodes.iter().zip(of_source) {
        assert_eq!(
            (&n.name, n.parent, n.active),
            (&s.name, s.parent, s.active),
            "{n:?} {s:?}"
        );
        let (a, b) = (n.rest, s.rest);
        assert!(close(&a.translation, &b.translation) && close(&a.rotation, &b.rotation) && close(&a.scale, &b.scale));
    }
    let on = |d: &Document| {
        let mut on: Vec<(u32, String)> = d.meshes.iter().map(|m| (m.node, m.name.clone())).collect();
        on.sort();
        on.into_iter().map(|(node, _)| node).collect::<Vec<_>>()
    };
    assert_eq!(on(document), on(&source));
    assert!(document.meshes.iter().all(|m| m.skin.is_none()));
    let role = document.world().unwrap();
    let rules = Rules {
        flight: true,
        eye_height: Some(EyeHeights { min: 0.5, max: 2.0 }),
    };
    assert_eq!(role.rules, rules);
    let station = Station {
        seat: 1,
        exit: 2,
        seated: true,
    };
    assert_eq!(role.stations, [station]);
    assert_eq!(role.spawn, Some(1));
    assert_eq!(world.scripts.as_ref().unwrap().bytes, civbb_corpus::TURNTABLE);

    // The turntable, node 3, points its +Z elsewhere once the script has run.
    let mut runtime = Runtime::default();
    runtime.add_world(&world);
    runtime.add_player();
    until(&mut runtime, |r| {
        let point = |p| transform_point(&r.islands()[0].matrix(3), p);
        point([0.0, 0.0, 1.0])[2] - point([0.0; 3])[2] < 0.5
    });

    for refused in [load_avatar(&path, &keys, 0, None), load_item(&path, &keys)] {
        let e = refused.err().unwrap();
        assert!(e.contains("it holds a world, not an"), "{e}");
    }
    std::fs::write(
        dir.join("lean.glb"),
        to_glb(&civbb_corpus::generate(&civbb_corpus::lean())),
    )
    .unwrap();
    stdout(&civbb(&dir, &["build", "lean.glb", "--key", "host.key"]));
    let e = load_world(&dir.join("lean.civpkg"), &keys, None).err().unwrap();
    assert!(e.contains("it holds an avatar, not a world"), "{e}");
}

#[test]
fn a_world_without_scripts_or_stations() {
    let dir = scratch("bare-world");
    let keys = keys(&dir);
    std::fs::write(dir.join("world.glb"), to_glb(&model())).unwrap();
    std::fs::write(dir.join("world.toml"), "name = \"Bare\"").unwrap();
    stdout(&build(&dir, "world.glb", "world.toml"));
    let world = load_world(&dir.join("world.civpkg"), &keys, None).unwrap();
    assert_eq!(world.avatar.world(), Some(&Default::default()));
    assert!(world.scripts.is_none());

    std::fs::write(dir.join("world.toml"), "name = \"Bare\"\nspawn = 3").unwrap();
    stdout(&build(&dir, "world.glb", "world.toml"));
    let world = load_world(&dir.join("world.civpkg"), &keys, None).unwrap();
    assert_eq!(world.avatar.world().unwrap().spawn, Some(3));
}

#[test]
fn what_a_world_refuses() {
    let dir = scratch("refused-worlds");
    keys(&dir);
    std::fs::write(dir.join("world.glb"), to_glb(&model())).unwrap();
    let humanoid = to_source_glb(&civbb_corpus::generate(&civbb_corpus::lean()));
    std::fs::write(dir.join("humanoid.glb"), humanoid).unwrap();
    // Two nodes of a name, as siblings and apart.
    let mut twins = model();
    twins.hierarchy.nodes.extend([node("Twin", 0), node("Twin", 0)]);
    twins.hierarchy.nodes.extend([node("Cousin", 0), node("Cousin", 1)]);
    std::fs::write(dir.join("twins.glb"), to_glb(&twins)).unwrap();
    // Node 1 is a child of node 2, so the import puts 2 first.
    let mut unordered = model();
    unordered.hierarchy.nodes[1].parent = Some(2);
    std::fs::write(dir.join("unordered.glb"), to_glb(&unordered)).unwrap();
    std::fs::write(dir.join("text.wasm"), "(module)").unwrap();
    std::fs::write(dir.join("turntable.wasm"), civbb_corpus::TURNTABLE).unwrap();

    let station = |seat: &str| format!("name = \"w\"\n[[stations]]\nseat = {seat}\nexit = \"Exit\"");
    let module = |file: &str| format!("name = \"w\"\nscripts = \"{file}\"");
    let order = "nodes have to come after their parents, under one root";
    let cases = [
        ("humanoid.glb", "name = \"w\"".to_owned(), "humanoid"),
        ("world.glb", module("none.wasm"), "scripts \"none.wasm\""),
        (
            "world.glb",
            "name = \"w\"\nspawn = \"Sofa\"".into(),
            "spawn: the model has no node called",
        ),
        ("world.glb", module("text.wasm"), "not a Wasm module"),
        (
            "world.glb",
            station("\"Sofa\""),
            "stations[0].seat: the model has no node",
        ),
        ("world.glb", station("99"), "stations[0].seat: the model has no node 99"),
        ("twins.glb", station("\"Twin\""), "stations[0].seat: two nodes"),
        ("twins.glb", station("\"Cousin\""), "stations[0].seat: two nodes"),
        ("unordered.glb", station("1"), order),
        ("unordered.glb", module("turntable.wasm"), order),
        (
            "world.glb",
            "name = \"w\"\n[rules]\neye_height = [2.0, 0.5]".into(),
            "rules.eye_height",
        ),
        ("world.glb", "name = \"w\"\ngravity = 1".into(), "gravity"),
        ("world.glb", "name = \" \"".into(), "name"),
    ];
    for (model, settings, says) in cases {
        let e = error(&dir, model, &settings);
        assert!(e.contains(says), "{settings}: {e}");
    }
    // Named by name, a model out of order will do.
    std::fs::write(dir.join("w.toml"), station("\"Seat\"")).unwrap();
    stdout(&build(&dir, "unordered.glb", "w.toml"));

    for more in [&["--item", "w.toml"][..], &["--measure", "--report", "r.json"]] {
        let args = [&["build", "world.glb", "--world", "w.toml", "--key", "host.key"], more];
        let o = civbb(&dir, &args.concat());
        assert_eq!(o.status.code(), Some(2), "{more:?}: {o:?}");
        assert!(String::from_utf8_lossy(&o.stderr).contains("--world"), "{o:?}");
    }
}
