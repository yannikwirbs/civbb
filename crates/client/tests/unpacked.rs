//! Loading a package with a cache folder keeps its textures unpacked there (ADR 0252).

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use civbb_client::package::{Handle, load_avatar};
use civbb_client::view::Texels;
use civbb_format::material::{ColorSpace, ImageFormat, Texture};
use civbb_format::package::{ContentKind, Header, Platform};
use civbb_format::{BlobId, FORMAT_VERSION, Package, SigningKey};

/// The levels of each of the package's textures.
fn levels(package: &Handle) -> Vec<&Vec<Vec<u8>>> {
    (package.textures.iter())
        .map(|t| match &t.as_ref().expect("unpacked").texels {
            Texels::Bc7(levels) => levels,
            Texels::Rgba8(_) => panic!("BC7"),
        })
        .collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = (std::fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_cache_folder_keeps_the_textures() {
    let dir = std::env::temp_dir().join(format!("civbb-unpacked-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    let mut package = Package {
        header: Header {
            format_version: FORMAT_VERSION,
            compiler: "test".into(),
            kind: ContentKind::Avatar,
            platform: Platform::Desktop,
            root: BlobId([0; 32]),
            cost: None,
        },
        blobs: BTreeMap::new(),
    };
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    for bytes in [
        &include_bytes!("data/etc1s.ktx2")[..],
        include_bytes!("data/xuastc.ktx2"),
    ] {
        avatar.textures.push(Texture {
            name: "t".into(),
            format: ImageFormat::Ktx2,
            color_space: ColorSpace::Srgb,
            blob: package.add_blob(bytes.to_vec()),
        });
    }
    let key = SigningKey::from_bytes(&[5; 32]);
    let (path, public) = (dir.join("a.civpkg"), dir.join("key"));
    std::fs::write(&path, package.with_document(&avatar).encode_signed(&key)).expect("written");
    let hex: String = (key.verifying_key().as_bytes().iter())
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(&public, hex).expect("written");

    let without = load_avatar(&path, &public, 0, None).expect("loaded");
    assert_eq!(names(&dir), ["a.civpkg", "key"]);

    let cache = dir.join("cache");
    let first = load_avatar(&path, &public, 0, Some(&cache)).expect("loaded");
    // Written after the avatar is handed over.
    let start = Instant::now();
    let kept = || {
        let names = names(&cache.join("unpacked"));
        names.iter().filter(|n| n.ends_with(".unpacked")).count()
    };
    let textures = first.textures.len();
    while kept() < 2 {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "{} of {textures} kept",
            kept()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let second = load_avatar(&path, &public, 0, Some(&cache)).expect("loaded");
    assert_eq!(levels(&first), levels(&without));
    assert_eq!(levels(&second), levels(&without));
    let _ = std::fs::remove_dir_all(&dir);
}
