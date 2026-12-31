//! The world the Unity exporter wrote (ADR 0288; `tools/unity-truth`, `WorldExportCase`, makes `unity/world.glb` and
//! `.toml`) through `civbb build --world` to what the client loads.

use std::path::{Path, PathBuf};

use civbb_client::package::load_world;
use civbb_core::math::{Pose, transform_point, world_matrices};
use civbb_format::world::{Asset, EyeHeights, Rules, StartValue, Station};

use crate::cli::{civbb, scratch, stdout};

fn build(dir: &Path, model: &str, settings: &str) -> std::process::Output {
    civbb(dir, &["build", model, "--world", settings, "--key", "host.key"])
}

fn keys(dir: &Path) -> PathBuf {
    stdout(&civbb(dir, &["keygen", "host.key"]));
    dir.join("host.key.pub")
}

/// Every object of the scene but the `EditorOnly` one: its name, its parent's and where it stands, in glTF's space.
const OBJECTS: &[(&str, &str, [f32; 3])] = &[
    ("Ground", "Test world", [0.0, 0.0, 0.0]),
    ("Turned", "Test world", [-1.0, 0.0, 2.0]),
    ("Below", "Turned", [-1.0, 1.0, 0.0]),
    ("Twin A", "Test world", [3.0, 0.5, 0.0]),
    ("Twin B", "Test world", [3.0, 0.5, 2.0]),
    ("Off", "Test world", [-3.0, 0.5, 0.0]),
    ("Unseen", "Test world", [-3.0, 0.5, 2.0]),
    ("Levels", "Test world", [0.0, 0.5, 5.0]),
    ("Near", "Levels", [0.0, 0.5, 5.0]),
    ("Far", "Levels", [0.0, 0.5, 5.0]),
    ("Wall", "Test world", [-5.0, 1.0, 0.0]),
    ("Pyramid", "Test world", [5.0, 0.0, 0.0]),
    ("Chair", "Test world", [0.0, 0.0, -3.0]),
    ("Chair exit", "Chair", [0.0, 0.0, -2.0]),
    ("Bench", "Test world", [-2.0, 0.0, -3.0]),
    ("Stool", "Test world", [-4.0, 0.0, -3.0]),
    ("Descriptor", "Test world", [0.0, 0.0, 0.0]),
    ("Start", "Descriptor", [-4.0, 0.0, 4.0]),
    ("Rules", "Test world", [0.0, 0.0, 0.0]),
    ("Radio", "Test world", [0.0, 1.0, 3.0]),
    ("Lamp", "Test world", [0.0, 3.0, 0.0]),
];

#[test]
fn a_unity_scene_becomes_a_world() {
    let dir = scratch("unity-world");
    let keys = keys(&dir);
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/unity");
    for file in ["world.glb", "world.toml"] {
        std::fs::copy(fixtures.join(file), dir.join(file)).unwrap();
    }
    stdout(&build(&dir, "world.glb", "world.toml"));
    let world = load_world(&dir.join("world.civpkg"), &keys, None).unwrap();
    let document = &world.avatar;
    assert_eq!(document.name, "Test world");

    let nodes = &document.hierarchy.nodes;
    let index = |name: &str| nodes.iter().position(|n| n.name == name).unwrap() as u32;
    assert_eq!(nodes.len(), OBJECTS.len() + 1);
    assert_eq!((nodes[0].name.as_str(), nodes[0].parent), ("Test world", None));
    let parents: Vec<_> = nodes.iter().map(|n| n.parent).collect();
    let locals: Vec<_> = nodes.iter().map(|n| n.rest).collect();
    let at = world_matrices(&parents, Pose::IDENTITY, &locals);
    for &(name, parent, place) in OBJECTS {
        let i = index(name) as usize;
        let above = nodes[i].parent.unwrap();
        assert!(above < i as u32, "{name}");
        assert_eq!(nodes[above as usize].name, parent, "{name}");
        let stands = transform_point(&at[i], [0.0; 3]);
        assert!(
            stands.iter().zip(place).all(|(a, b)| (a - b).abs() < 1e-4),
            "{name}: {stands:?}"
        );
        assert_eq!(nodes[i].active, name != "Off", "{name}");
    }

    // Each drawn object has its own mesh, shared or not; the lower LOD level has none.
    let mut drawn: Vec<(&str, bool)> = (document.meshes.iter())
        .map(|m| (nodes[m.node as usize].name.as_str(), m.hidden))
        .collect();
    drawn.sort_unstable();
    let meshes = [
        "Below", "Ground", "Near", "Off", "Pyramid", "Twin A", "Twin B", "Unseen",
    ];
    assert_eq!(drawn, meshes.map(|name| (name, name == "Unseen")));
    assert!(
        document
            .meshes
            .iter()
            .all(|m| m.skin.is_none() && !m.indices.is_empty())
    );

    let role = document.world().unwrap();
    let rules = Rules {
        flight: true,
        eye_height: Some(EyeHeights { min: 0.5, max: 2.0 }),
    };
    assert_eq!(role.rules, rules);
    assert_eq!(role.spawn, Some(index("Start")));
    let station = |seat, exit, seated| Station {
        seat: index(seat),
        exit: index(exit),
        seated,
    };
    let stations = [station("Chair", "Chair exit", true), station("Bench", "Bench", false)];
    assert_eq!(role.stations, stations);
    let [source] = &document.audio.sources[..] else {
        panic!("{:?}", document.audio)
    };
    assert_eq!(source.node, index("Radio"));
    assert!(source.looping && source.clip.is_some());
}

/// `scripted.*` is what `WorldScriptsCase` of `tools/unity-truth` wrote (ADR 0292): the module under the name the
/// exporter's settings file gives it, and what the scripts may name (ADR 0294).
#[test]
fn a_unity_scene_brings_its_scripts() {
    let dir = scratch("unity-scripted-world");
    let keys = keys(&dir);
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/unity");
    for (file, as_) in [
        ("scripted.glb", "scripted.glb"),
        ("scripted.toml", "scripted.toml"),
        ("scripted.wasm", "scripts.wasm"),
    ] {
        std::fs::copy(fixtures.join(file), dir.join(as_)).unwrap();
    }
    stdout(&build(&dir, "scripted.glb", "scripted.toml"));
    let world = load_world(&dir.join("scripted.civpkg"), &keys, None).unwrap();
    let module = std::fs::read(fixtures.join("scripted.wasm")).unwrap();
    assert_eq!(world.scripts.as_ref().map(|s| &s.bytes), Some(&module));

    let document = &world.avatar;
    let named = document.world().unwrap().scripts.as_ref().unwrap();
    let node = |n: u32| document.hierarchy.nodes[n as usize].name.as_str();
    let assets: Vec<_> = (named.assets.iter())
        .map(|a| match *a {
            Asset::Material(i) => ("material", document.materials[i as usize].name.as_str()),
            Asset::Mesh(i) => ("mesh", node(document.meshes[i as usize].node)),
            Asset::Texture(i) => ("texture", document.textures[i as usize].name.as_str()),
            Asset::Clip(i) => ("clip", document.audio.clips[i as usize].name.as_str()),
        })
        .collect();
    let expected = [
        ("material", "Red"),
        ("mesh", "Unseen mesh"),
        ("texture", "picture"),
        ("clip", "chime"),
        ("material", "Spare"),
        ("mesh", "Door"),
        ("clip", "tone"),
    ];
    assert_eq!(assets, expected);
    let objects: Vec<_> = named.objects.iter().map(|o| (node(o.node), o.kinds)).collect();
    let expected = [
        ("Door", 13),
        ("Bell", 13),
        ("Quiet bell", 13),
        ("Things", 397),
        ("Plain", 384),
        ("Probe", 528),
        ("Remote", 2048),
        ("Plain pickup", 2048),
    ];
    assert_eq!(objects, expected);
    assert_eq!(
        named.objects[0].values,
        [(15, StartValue::Asset(0)), (16, StartValue::Asset(5))]
    );
    let text = |s: &str| StartValue::Text(s.into());
    assert_eq!(
        named.objects[6].values,
        [
            (19, StartValue::Number(0.0)),
            (20, StartValue::Number(1.0)),
            (21, text("take")),
            (22, text("press"))
        ]
    );
}
