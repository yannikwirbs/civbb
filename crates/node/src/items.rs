//! The items a node offers (ADR 0217): the packages in a folder, known by their heads; nothing of their content is read.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use civbb_format::Package;
use civbb_format::package::{ContentKind, MAX_HEAD};
use civbb_protocol::thing::{Item, MAX_ITEM_NAME, MAX_ITEMS};

/// The packages in `dir` by the names of their files, and a line for each `.civpkg` there that is left out.
pub fn read(dir: &Path) -> io::Result<(Vec<Item>, Vec<String>)> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "civpkg") {
            paths.push(path);
        }
    }
    // Folders list their files in any order.
    paths.sort();
    let (mut items, mut left_out) = (Vec::new(), Vec::new());
    for path in paths {
        match package(&path) {
            _ if items.len() == MAX_ITEMS => {
                left_out.push(format!("{}: more than {MAX_ITEMS} items", path.display()));
            }
            Ok(package) => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let name = name[..name.floor_char_boundary(MAX_ITEM_NAME)].to_owned();
                items.push(Item { package, name });
            }
            Err(e) => left_out.push(format!("{}: {e}", path.display())),
        }
    }
    Ok((items, left_out))
}

/// The content id of the item at `path`, from its head; other content is refused.
fn package(path: &Path) -> Result<[u8; 32], String> {
    let mut bytes = Vec::new();
    (File::open(path).and_then(|f| f.take(MAX_HEAD as u64).read_to_end(&mut bytes))).map_err(|e| e.to_string())?;
    match Package::peek(&bytes).map_err(|e| e.to_string())? {
        (id, ContentKind::Item) => Ok(id.0),
        (_, kind) => Err(format!("it holds an {kind}, not an item")),
    }
}

#[cfg(test)]
mod tests {
    use civbb_format::{BlobId, package};
    use civbb_protocol::token::SigningKey;

    use super::*;

    fn item(content: &[u8]) -> Package {
        let header = package::Header {
            format_version: civbb_format::FORMAT_VERSION,
            compiler: "test".into(),
            kind: ContentKind::Item,
            platform: package::Platform::Desktop,
            root: BlobId([0; 32]),
            cost: None,
        };
        let mut package = Package {
            header,
            blobs: Default::default(),
        };
        package.add_blob(content.to_vec());
        package
    }

    #[test]
    fn the_folder_is_the_list_by_name_and_what_is_no_package_is_left_out() {
        let dir = std::env::temp_dir().join(format!("civbb-items-{}", std::process::id()));
        // A test that was killed leaves it to whoever gets its number next.
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a folder");
        let write = |name: &str, bytes: &[u8]| fs::write(dir.join(name), bytes).expect("written");
        let file = |content: &[u8]| item(content).encode_signed(&SigningKey::from_bytes(&[7; 32]));
        write("Tee.civpkg", &file(b"tea"));
        // The head is enough.
        let cup = file(&[1; 5000]);
        write("Cup.civpkg", &cup[..cup.len() - 4000]);
        write("broken.civpkg", &cup[..40]);
        let mut avatar = item(b"tea");
        avatar.header.kind = ContentKind::Avatar;
        write("Me.civpkg", &avatar.encode_signed(&SigningKey::from_bytes(&[7; 32])));
        write("README.txt", b"no item");
        // 63 bytes and then one letter of two.
        write(&format!("{}\u{e4}.civpkg", "z".repeat(63)), &file(b"long"));
        let (items, left_out) = read(&dir).expect("readable");
        let found: Vec<_> = items.iter().map(|i| (i.name.as_str(), i.package)).collect();
        let long = "z".repeat(63);
        let want = [
            ("Cup", item(&[1; 5000]).id().0),
            ("Tee", item(b"tea").id().0),
            (&long, item(b"long").id().0),
        ];
        assert_eq!(found, want);
        assert_eq!(left_out.len(), 2, "{left_out:?}");
        assert!(
            left_out[0].contains("it holds an avatar") && left_out[1].contains("broken"),
            "{left_out:?}"
        );

        for i in 0..MAX_ITEMS {
            write(&format!("A{i:02}.civpkg"), &file(b"tea"));
        }
        let (items, left_out) = read(&dir).expect("readable");
        assert_eq!((items.len(), &*items[63].name, left_out.len()), (MAX_ITEMS, "A63", 5));
        fs::remove_dir_all(&dir).expect("removed");
        assert!(read(&dir).is_err());
    }
}
