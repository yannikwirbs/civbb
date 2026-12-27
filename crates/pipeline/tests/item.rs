//! Items (ADR 0217) from a model and a settings file through `civbb build --item` to what the client loads, and what is refused
//! on the way.

use std::path::{Path, PathBuf};

use civbb_client::frame::Runtime;
use civbb_client::package::{Handle, load_avatar, load_item};
use civbb_core::math::Pose;
use civbb_corpus::{gltf::to_glb, items};
use civbb_format::item::{Grip, Item};
use civbb_format::material::ColorSpace;
use civbb_format::package::ContentKind;
use civbb_format::{Package, ReadLimits, Role, SigningKey};

use crate::cli::{civbb, scratch, stdout};

fn error(dir: &Path, args: &[&str]) -> String {
    let o = civbb(dir, args);
    assert_eq!(o.status.code(), Some(1), "{args:?}: {o:?}");
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Shows `item` for some frames, as whoever draws the toy box will.
fn show(item: Handle) {
    let mut runtime = Runtime::default();
    runtime.extract_to_snapshot();
    runtime.spawn_package(&item, 1, true, Pose::IDENTITY);
    for _ in 0..3 {
        runtime.step(1.0 / 60.0);
    }
    let islands = runtime.islands();
    assert!(!islands[0].drawn().is_empty() && islands[0].drawn().iter().all(|d| *d));
}

/// Every example, built, read back, and shown.
#[test]
fn the_examples_become_items() {
    let dir = scratch("items");
    stdout(&civbb(&dir, &["keygen", "host.key"]));
    let keys = dir.join("host.key.pub");
    for item in items::items() {
        let [glb, toml, out] = ["glb", "toml", "civpkg"].map(|x| format!("{}.{x}", item.file));
        std::fs::write(dir.join(&glb), to_glb(&item.model)).unwrap();
        std::fs::write(dir.join(&toml), item.settings).unwrap();
        if let Some((name, bytes)) = &item.image {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        stdout(&civbb(&dir, &["build", &glb, "--item", &toml, "--key", "host.key"]));
        let checked = stdout(&civbb(&dir, &["validate", &out, "--key", "host.key"]));
        assert!(checked.contains("item valid"), "{checked}");
        stdout(&civbb(&dir, &["inspect", &out, "--key", "host.key"]));

        let path = dir.join(&out);
        let bytes = std::fs::read(&path).unwrap();
        let (id, kind) = Package::peek(&bytes).unwrap();
        assert_eq!(kind, ContentKind::Item);
        let loaded = load_item(&path, &keys).unwrap();
        assert_eq!(loaded.content.unwrap().0, id.0);
        let grip = loaded.avatar.item().unwrap().grip;
        assert!(grip.position.iter().any(|c| *c != 0.0), "{grip:?}");
        let wear = loaded.avatar.item().unwrap().wear;
        let worn = ["party-hat", "dream-glasses"].contains(&item.file);
        assert_eq!(wear.is_some(), worn, "{wear:?}");
        let effects = loaded.avatar.item().unwrap().effects;
        assert_eq!(
            effects.is_some(),
            ["dream-glasses", "star-wand"].contains(&item.file),
            "{effects:?}"
        );
        let image = effects.and_then(|e| e.image);
        assert_eq!(image.is_some(), item.file == "star-wand", "{image:?}");
        if let Some(i) = image {
            assert_eq!(
                [i.opacity, i.size, i.spin, i.pulse, i.zoom, i.speed],
                [1.0, 1.0, 1.0, 0.5, 0.5, 1.0]
            );
            // A texture of its own still: neither packed into an atlas nor dropped as unused.
            let texture = &loaded.avatar.textures[i.texture as usize];
            assert_eq!(
                (texture.name.as_str(), texture.color_space),
                ("effect image", ColorSpace::Srgb)
            );
            let decoded = loaded.textures[i.texture as usize].as_ref().expect("decoded");
            assert_eq!((decoded.width, decoded.height), (256, 256));
        } else if let Some(e) = effects {
            assert_eq!([e.hue, e.hue_speed, e.wobble, e.wobble_speed], [0.25, 0.3, 0.25, 0.3]);
            assert_eq!([e.grey, e.blur, e.blocks, e.edges, e.waves], [0.0, 0.0, 0.0, 0.3, 4.0]);
        }
        assert!(item.settings.contains(&format!("name = {:?}", loaded.avatar.name)));
        show(loaded);

        let refused = load_avatar(&path, &keys, 0, None).err().unwrap();
        assert!(refused.contains("holds an item, not an avatar"), "{refused}");
    }

    // The same model as an avatar, which is no item.
    stdout(&civbb(
        &dir,
        &["build", "rubber-duck.glb", "--key", "host.key", "-o", "avatar.civpkg"],
    ));
    let refused = load_item(&dir.join("avatar.civpkg"), &keys).err().unwrap();
    assert!(refused.contains("holds an avatar, not an item"), "{refused}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_makes_no_item_is_refused() {
    let dir = scratch("no-items");
    stdout(&civbb(&dir, &["keygen", "host.key"]));
    let write = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
    let duck = &items::items()[0];
    write("duck.glb", &to_glb(&duck.model));
    write("duck.toml", duck.settings.as_bytes());
    let png = |w: u32, h: u32| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let image = image::RgbaImage::new(w, h);
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    };
    write("wide.png", &png(8, 4));
    write("text.png", b"not an image");
    // Beside the folder of the settings, not in it.
    std::fs::create_dir_all(dir.join("in")).unwrap();
    write("x.png", &png(4, 4));
    let pictured = |file: &str| format!("name = \"Duck\"\n[effects.image]\nfile = {file:?}\n");
    write("none-such.toml", pictured("none.png").as_bytes());
    write("wide.toml", pictured("wide.png").as_bytes());
    write("text.toml", pictured("text.png").as_bytes());
    write("in/out.toml", pictured("../x.png").as_bytes());
    let lean = civbb_corpus::generate(&civbb_corpus::lean());
    write("avatar.glb", &civbb_corpus::gltf::to_source_glb(&lean));
    write("typo.toml", b"name = \"Duck\"\n[girp]\n");
    write("long.toml", &[b' '; 100_000]);
    let mut dense = duck.model.clone();
    let mesh = &mut dense.meshes[0];
    mesh.positions.resize(70_000, [0.0; 3]);
    mesh.normals.resize(70_000, [0.0, 1.0, 0.0]);
    write("dense.glb", &to_glb(&dense));
    let mut empty = duck.model.clone();
    empty.meshes.clear();
    write("empty.glb", &to_glb(&empty));
    for (model, settings, why) in [
        ("avatar.glb", "duck.toml", "humanoid"),
        ("duck.glb", "typo.toml", "typo.toml: "),
        ("duck.glb", "long.toml", "more than"),
        ("duck.glb", "none.toml", "none.toml: "),
        ("dense.glb", "duck.toml", "vertices"),
        ("empty.glb", "duck.toml", "nothing to show"),
        ("duck.glb", "none-such.toml", "\"none.png\": no file"),
        ("duck.glb", "wide.toml", "\"wide.png\": 8 x 4 texels"),
        ("duck.glb", "text.toml", "\"text.png\": not PNG or JPEG"),
        ("duck.glb", "in/out.toml", "\"../x.png\": no file"),
    ] {
        let args = [
            "build",
            model,
            "--item",
            settings,
            "--key",
            "host.key",
            "-o",
            "out.civpkg",
        ];
        let error = error(&dir, &args);
        assert!(error.contains(why), "{model} {settings}: {error}");
        assert!(!dir.join("out.civpkg").exists(), "{model} {settings}");
    }
    let measured = [
        "build",
        "duck.glb",
        "--item",
        "duck.toml",
        "--key",
        "host.key",
        "--report",
        "r.json",
        "--measure",
    ];
    assert_eq!(civbb(&dir, &measured).status.code(), Some(2), "nothing measures items");
    // A model in centimetres.
    let mut huge = duck.model.clone();
    huge.hierarchy.nodes[0].rest.scale = [100.0; 3];
    write("huge.glb", &to_glb(&huge));
    let o = civbb(&dir, &["build", "huge.glb", "--item", "duck.toml", "--key", "host.key"]);
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && said.contains("in metres?"), "{said}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Packages that no compiler writes: whoever signs can put anything into them.
#[test]
fn a_lying_package_is_refused() {
    let dir = scratch("lying-items");
    stdout(&civbb(&dir, &["keygen", "host.key"]));
    let key = SigningKey::from_bytes(&std::fs::read(dir.join("host.key")).unwrap().try_into().unwrap());
    let duck = &items::items()[0];
    std::fs::write(dir.join("duck.glb"), to_glb(&duck.model)).unwrap();
    std::fs::write(dir.join("duck.toml"), duck.settings).unwrap();
    stdout(&civbb(
        &dir,
        &["build", "duck.glb", "--item", "duck.toml", "--key", "host.key"],
    ));
    let bytes = std::fs::read(dir.join("duck.civpkg")).unwrap();
    let limits = ReadLimits::of(ContentKind::Item);
    let good = Package::decode_verified(&bytes, &key.verifying_key(), &limits).unwrap();
    let load = |package: &Package| {
        let path: PathBuf = dir.join("lie.civpkg");
        std::fs::write(&path, package.encode_signed(&key)).unwrap();
        let keys = dir.join("host.key.pub");
        [load_item(&path, &keys), load_avatar(&path, &keys, 0, None)].map(|r| r.err().unwrap_or_default())
    };
    assert_eq!(load(&good)[0], "");

    // An item that calls itself an avatar.
    let mut lie = good.clone();
    lie.header.kind = ContentKind::Avatar;
    let [as_item, as_avatar] = load(&lie);
    assert!(
        as_item.contains("not an item") && as_avatar.contains("disagree"),
        "{as_item}; {as_avatar}"
    );

    let mut document = good.document(&limits).unwrap();
    document.role = Role::Item(Item {
        grip: Grip {
            position: [0.0; 3],
            rotation: [0.0; 4],
        },
        wear: None,
        effects: None,
    });
    let [as_item, _] = load(&good.clone().with_document(&document));
    assert!(as_item.contains("invalid item: item.grip"), "{as_item}");

    let mut large = good.clone();
    large.add_blob(vec![0; limits.max_blob_bytes as usize + 1]);
    let [as_item, as_avatar] = load(&large);
    assert!(
        as_item.contains("limit exceeded") && as_avatar.contains("not an avatar"),
        "{as_item}; {as_avatar}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
