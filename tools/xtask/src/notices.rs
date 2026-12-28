//! The third-party notices that go with the released programs (#234, ADR 0181): the licence texts of every crate built into
//! them, read from the crates themselves, for the zip and for the node's image (ADR 0277).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{quiet, root};

/// Build dependencies whose data ends up in a program, which cargo cannot tell: the ear responses of `civbb-audio`.
const DATA: &[&str] = &["openjoc-hrtf-sadie-ii-d1-ku100"];

/// What those ask for beyond their licence texts (ADR 0165; crates/audio/README.md).
const SADIE: &str = "The client's ear responses are from the SADIE II Database, subject D1 (Neumann KU 100), The Audio Lab, \
University of York (Cal Armstrong, Lewis Thresh, Gavin Kearney), Apache License 2.0, \
https://doi.org/10.5281/zenodo.12092466. They were changed: reduced and resampled in direction.";

/// The node's image (`tools/docker/Dockerfile`).
const IMAGE_TARGET: &str = "x86_64-unknown-linux-gnu";
/// The program that has [`DATA`] built into it.
const CLIENT: &str = "civbb-client";

/// One crate built into the programs.
pub struct Dependency {
    pub name: String,
    pub version: String,
    /// Where its source lies.
    pub dir: PathBuf,
    licence: String,
    authors: String,
}

/// The third-party crates in `programs` as built for `target`, and with the client those of [`DATA`].
pub fn dependencies(programs: &[&str], target: &str) -> Result<Vec<Dependency>, String> {
    let mut args = vec!["tree", "--quiet", "--target", target, "--edges", "normal,no-proc-macro"];
    args.extend(["--prefix", "none", "--format", "{p}"]);
    for p in programs {
        args.extend(["-p", p]);
    }
    let tree = quiet("cargo", &args)?;
    let data: &[&str] = if programs.contains(&CLIENT) { DATA } else { &[] };
    // `name v1.2.3`, then a path for our own crates and `(*)` for repeated ones.
    let built: Vec<(&str, &str)> = (tree.lines())
        .filter_map(|l| {
            let mut words = l.split(' ');
            Some((words.next()?, words.next()?.strip_prefix('v')?))
        })
        .collect();
    let args = [
        "metadata",
        "--quiet",
        "--format-version",
        "1",
        "--filter-platform",
        target,
    ];
    let meta: Value = serde_json::from_str(&quiet("cargo", &args)?).map_err(|e| e.to_string())?;
    let mut found = BTreeMap::new();
    for p in meta["packages"].as_array().into_iter().flatten() {
        let text = |key: &str| p[key].as_str().unwrap_or_default().to_owned();
        let (name, version) = (text("name"), text("version"));
        let third_party = !p["source"].is_null();
        if third_party && (data.contains(&name.as_str()) || built.contains(&(&name, &version))) {
            let authors = p["authors"].as_array().into_iter().flatten().filter_map(Value::as_str);
            let dependency = Dependency {
                dir: PathBuf::from(text("manifest_path")).with_file_name(""),
                licence: text("license"),
                authors: authors.collect::<Vec<_>>().join(", "),
                name: name.clone(),
                version: version.clone(),
            };
            found.insert((name, version), dependency);
        }
    }
    match data.iter().find(|d| !found.keys().any(|(name, _)| name == *d)) {
        Some(gone) => Err(format!("{gone} is no longer a dependency: update DATA in notices.rs")),
        None => Ok(found.into_values().collect()),
    }
}

/// Whether a file of this name holds a licence or notice, and no code about one.
fn is_licence(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_uppercase();
    let starts = [
        "LICENSE",
        "LICENCE",
        "COPYING",
        "COPYRIGHT",
        "NOTICE",
        "UNLICENSE",
        "ATTRIBUTION",
    ];
    let code = [
        ".RS", ".C", ".H", ".PY", ".JSON", ".TOML", ".ADOC", ".LICENSE", ".HTML", ".YML",
    ];
    starts.iter().any(|s| name.starts_with(s)) && !code.iter().any(|e| name.ends_with(e))
}

/// The licence files anywhere in `dir`: C libraries a crate carries along have their own.
fn licence_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = (fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            licence_files(&path, out);
        } else if is_licence(&path) {
            out.push(path);
        }
    }
}

/// The licence texts of `d`. A crate without a file gets the standard text of the licence it names.
fn texts(d: &Dependency, mit: &str) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    licence_files(&d.dir, &mut files);
    let texts: Vec<String> = (files.iter())
        .filter_map(|f| fs::read(f).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).replace("\r\n", "\n").trim().to_owned())
        .filter(|t| !t.is_empty())
        .collect();
    if !texts.is_empty() {
        Ok(texts)
    } else if d.licence.contains("Apache-2.0") {
        Ok(vec!["Apache License 2.0: see LICENSE-APACHE.txt.".into()])
    } else if d.licence.contains("MIT") {
        let holder = match d.authors.as_str() {
            "" => format!("the authors of {}", d.name),
            authors => authors.to_owned(),
        };
        let body = mit.split_once("Permission is").ok_or("LICENSE-MIT has another form")?.1;
        Ok(vec![format!(
            "MIT License\n\nCopyright (c) {holder}\n\nPermission is{}",
            body.trim_end()
        )])
    } else if d.licence == "BSL-1.0" {
        // It asks for its text beside sources only (ADR 0229).
        Ok(vec![
            "Boost Software License 1.0: https://www.boost.org/LICENSE_1_0.txt".into(),
        ])
    } else {
        Err(format!(
            "{} {} ({:?}) carries no licence text",
            d.name, d.version, d.licence
        ))
    }
}

/// The crate `d` is named after, `sonora` for `sonora-aec3`, if it has the same licence: one project often has several crates
/// and the text not in every one.
fn main_crate<'a>(d: &Dependency, dependencies: &'a [Dependency]) -> Option<&'a Dependency> {
    let named_after = |o: &&Dependency| d.name.strip_prefix(&o.name).is_some_and(|rest| rest.starts_with('-'));
    dependencies.iter().filter(named_after).find(|o| o.licence == d.licence)
}

/// The notices of `dependencies` as one text: who is in, then each licence text once with the crates it is from.
pub fn text(dependencies: &[Dependency]) -> Result<String, String> {
    let mit = fs::read_to_string(root().join("LICENSE-MIT")).map_err(|e| e.to_string())?;
    let mut out = "CIVBB contains the work of others. Many thanks to them.\n\n".to_owned();
    if dependencies.iter().any(|d| DATA.contains(&d.name.as_str())) {
        out += SADIE;
        out += "\n\n";
    }
    out += "The Rust standard library is in the programs; its notices are in rust-standard-library.html.\n\nThe crates \
            in them, with the licences each one is offered under (where one of several is the GPL, we use another):\n\n";
    // Texts that differ only in line breaks and indentation are one.
    let mut by_text: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for d in dependencies {
        let name = format!("{} {}", d.name, d.version);
        out += &format!("  {name}: {}\n", d.licence);
        let own = texts(d, &mit);
        let found = own.or_else(|e| main_crate(d, dependencies).map_or(Err(e), |main| texts(main, &mit)));
        for text in found? {
            let key = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let (_, users) = by_text.entry(key).or_insert((text, Vec::new()));
            if users.last() != Some(&name) {
                users.push(name.clone());
            }
        }
    }
    let line = "=".repeat(100);
    for (text, users) in by_text.values() {
        out += &format!("\n{line}\n{}\n{line}\n\n{text}\n", users.join(", "));
    }
    Ok(out)
}

/// Writes into `dir`, which exists, what every release carries: our licences, the notices of `dependencies` and those of
/// the Rust standard library.
pub fn folder(
    dir: &Path,
    dependencies: &[Dependency],
    write: fn(&Path, &str) -> Result<(), String>,
) -> Result<(), String> {
    for name in ["LICENSE-MIT", "LICENSE-APACHE", "LICENSE-AGPL-3.0"] {
        let from = root().join(name);
        let text = fs::read_to_string(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        write(&dir.join(format!("{name}.txt")), &text)?;
    }
    write(&dir.join("third-party.txt"), &text(dependencies)?)?;
    let std = "share/doc/rust/COPYRIGHT-library.html";
    let sysroot = quiet("rustc", &["--print", "sysroot"])?;
    fs::copy(
        Path::new(sysroot.trim()).join(std),
        dir.join("rust-standard-library.html"),
    )
    .map_err(|e| format!("{std} of the Rust toolchain: {e}"))?;
    Ok(())
}

/// `cargo xtask notices <out dir>`: the licences folder of the node's image.
pub fn image(out: Option<&String>) -> Result<(), String> {
    let out = Path::new(out.ok_or("usage: cargo xtask notices <out dir>")?);
    fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let dependencies = dependencies(&["civbb-node"], IMAGE_TARGET)?;
    folder(out, &dependencies, |path, text| {
        fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crate_without_a_licence_text_gets_the_standard_one_or_fails() {
        let bare = |licence: &str, authors: &str| Dependency {
            name: "bare".into(),
            version: "1.0.0".into(),
            dir: "no such directory".into(),
            licence: licence.into(),
            authors: authors.into(),
        };
        let mit = "MIT License\n\nCopyright (c) us\n\nPermission is hereby granted\n";
        let text = &texts(&bare("MIT", "Ann"), mit).expect("standard text")[0];
        assert_eq!(text, "MIT License\n\nCopyright (c) Ann\n\nPermission is hereby granted");
        assert!(texts(&bare("MIT OR Apache-2.0", ""), mit).expect("standard text")[0].contains("LICENSE-APACHE.txt"));
        assert!(texts(&bare("BSL-1.0", ""), mit).expect("where it is")[0].contains("LICENSE_1_0"));
        assert!(texts(&bare("BSD-3-Clause", "Ann"), mit).is_err());
    }

    #[test]
    fn a_crate_is_named_after_the_main_one_of_its_project() {
        let [main, part, other, free] = [
            ("sound", "BSD-3-Clause"),
            ("sound-echo", "BSD-3-Clause"),
            ("sounder", "BSD-3-Clause"),
            ("sound-free", "ISC"),
        ]
        .map(|(name, licence)| Dependency {
            name: name.into(),
            version: "1.0.0".into(),
            dir: PathBuf::new(),
            licence: licence.into(),
            authors: String::new(),
        });
        let all = [main];
        let found = |d: &Dependency| main_crate(d, &all).map(|m| m.name.as_str());
        assert_eq!(
            [&part, &other, &free, &all[0]].map(found),
            [Some("sound"), None, None, None]
        );
    }

    #[test]
    fn licence_files_are_told_from_code() {
        for name in [
            "LICENSE",
            "license-mit",
            "COPYING.txt",
            "LICENSE.md",
            "NOTICE",
            "UNLICENSE",
        ] {
            assert!(is_licence(Path::new(name)), "{name}");
        }
        for name in ["licenses.rs", "abi.json.license", "README.md", "copyright.py"] {
            assert!(!is_licence(Path::new(name)), "{name}");
        }
    }
}
