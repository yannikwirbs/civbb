//! `cargo xtask pack`: the zip that people without build tools start CIVBB from (#257, ADR 0181): client, node, compiler,
//! OpenXR loader, example items (ADR 0217), start scripts, a one-page guide and the third-party notices.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::notices::{self, Dependency};
use crate::{quiet, root};

const TARGET: &str = "x86_64-pc-windows-msvc";
/// Crates and their programs.
const PROGRAMS: [(&str, &str); 3] = [
    ("civbb-client", "civbb-client"),
    ("civbb-node", "civbb-node"),
    ("civbb-pipeline", "civbb"),
];
const SOURCE: &str = "https://github.com/yannikwirbs/civbb";

/// The OpenXR loader's sources in the crate `openxr-sys`, without the parts for Android.
const LOADER: &[&str] = &[
    "src/loader/api_layer_interface.cpp",
    "src/loader/loader_core.cpp",
    "src/loader/loader_init_data.cpp",
    "src/loader/loader_instance.cpp",
    "src/loader/loader_logger.cpp",
    "src/loader/loader_logger_recorders.cpp",
    "src/loader/loader_properties.cpp",
    "src/loader/manifest_file.cpp",
    "src/loader/runtime_interface.cpp",
    "src/loader/xr_generated_loader.cpp",
    "src/common/filesystem_utils.cpp",
    "src/common/object_info.cpp",
    "src/xr_generated_dispatch_table_core.c",
    "src/external/jsoncpp/src/lib_json/json_reader.cpp",
    "src/external/jsoncpp/src/lib_json/json_value.cpp",
    "src/external/jsoncpp/src/lib_json/json_writer.cpp",
];

/// Writes `target/pack/civbb-<commit>.zip`.
pub fn pack() -> Result<(), String> {
    if !cfg!(all(windows, target_env = "msvc")) {
        return Err("the zip is for Windows and is built there".into());
    }
    let error = |e: std::io::Error| e.to_string();
    let commit = quiet("git", &["rev-parse", "--short=10", "HEAD"])?.trim().to_owned();
    let dependencies = notices::dependencies(&PROGRAMS.map(|(krate, _)| krate), TARGET)?;
    let target = root().join("target");
    let built = build(&target)?;

    let out = target.join("pack");
    let dir = out.join("CIVBB");
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(error)?;
    }
    let licences = dir.join("licences");
    fs::create_dir_all(&licences).map_err(error)?;
    fs::create_dir_all(dir.join("shared/items")).map_err(error)?;
    for (_, program) in PROGRAMS {
        let file = format!("{program}.exe");
        fs::copy(built.join(&file), dir.join(&file)).map_err(|e| format!("{file}: {e}"))?;
    }
    openxr_loader(
        &dependencies,
        &target.join("openxr-loader"),
        &dir.join("openxr_loader.dll"),
    )?;

    let key = items(&built, &out.join("items"), &dir.join("shared/items"))?;

    let texts = root().join("tools/xtask/pack");
    let copy = |from: PathBuf, to: PathBuf| {
        let text = fs::read_to_string(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        write(&to, &text.replace("@COMMIT@", &commit).replace("@SOURCE@", SOURCE))
    };
    for file in ["README.txt", "host.cmd", "join.cmd", "shared/what goes here.txt"] {
        copy(texts.join(file), dir.join(file))?;
    }
    for name in ["LICENSE-MIT", "LICENSE-APACHE", "LICENSE-AGPL-3.0"] {
        copy(root().join(name), licences.join(format!("{name}.txt")))?;
    }
    copy(texts.join("licences.txt"), licences.join("CIVBB.txt"))?;
    write(&licences.join("third-party.txt"), &notices::text(&dependencies)?)?;
    let std = "share/doc/rust/COPYRIGHT-library.html";
    let sysroot = quiet("rustc", &["--print", "sysroot"])?;
    fs::copy(
        Path::new(sysroot.trim()).join(std),
        licences.join("rust-standard-library.html"),
    )
    .map_err(|e| format!("{std} of the Rust toolchain: {e}"))?;

    nothing_private(&dir, &key)?;
    let zip = out.join(format!("civbb-{commit}.zip"));
    let windows = std::env::var("SystemRoot").map_err(|e| format!("SystemRoot: {e}"))?;
    // Windows' own tar writes zip files; Git Bash's, which may come first on the path, does not.
    let tar = Path::new(&windows).join("System32/tar.exe");
    let (tar, zip_name, out_name) = (tar.to_string_lossy(), zip.to_string_lossy(), out.to_string_lossy());
    quiet(&tar, &["-a", "-c", "-f", &zip_name, "-C", &out_name, "CIVBB"])?;
    let size = fs::metadata(&zip).map_err(error)?.len();
    eprintln!("xtask: wrote {} ({:.1} MB)", zip.display(), size as f64 / 1e6);
    if !quiet("git", &["status", "--porcelain"])?.trim().is_empty() {
        eprintln!(
            "xtask: only for trying out: it has changes that no commit holds, and it names {commit} as its source"
        );
    } else if quiet("git", &["branch", "--remotes", "--contains", "HEAD"])?
        .trim()
        .is_empty()
    {
        eprintln!("xtask: push {commit} before you hand it out: the node's licence promises its source there");
    }
    Ok(())
}

/// Text as Windows' older programs want it: `cmd` misreads scripts with bare line feeds.
fn write(path: &Path, text: &str) -> Result<(), String> {
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Builds the programs and the example items' generator, and returns where they are. They need no C++ runtime installed, and
/// name no directory of this PC. A target directory of their own keeps these flags from rebuilding everybody's release build.
fn build(target: &Path) -> Result<PathBuf, String> {
    let mut flags = vec!["-Ctarget-feature=+crt-static".to_owned()];
    let home = |var: &str, dir: &str| {
        let user = std::env::var("USERPROFILE").unwrap_or_default();
        std::env::var(var).unwrap_or_else(|_| format!("{user}\\{dir}"))
    };
    let root = root().to_string_lossy().into_owned();
    for (from, to) in [(home("CARGO_HOME", ".cargo"), "cargo"), (root, "civbb")] {
        flags.push(format!("--remap-path-prefix={from}={to}"));
    }
    let target = target.join("pack-build");
    // The compiler on its own: in one build its crates' features would be the client's too.
    let [client, node, compiler] = PROGRAMS.map(|(krate, _)| krate);
    let compiler = ["-p", compiler, "--bins", "-p", "civbb-corpus", "--example", "items"];
    for what in [&["-p", client, "-p", node][..], &compiler] {
        eprintln!("xtask: building in release: {}", what.join(" "));
        let status = Command::new("cargo")
            .args(["build", "--release", "--quiet", "--target", TARGET, "--target-dir"])
            .arg(&target)
            .args(what)
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .current_dir(crate::root())
            .status()
            .map_err(|e| format!("cargo: {e}"))?;
        status.success().then_some(()).ok_or("the release build failed")?;
    }
    Ok(target.join(TARGET).join("release"))
}

/// Puts the example items into `dir`, with the public key they are signed with. The key itself is made here for them alone, in
/// `work`, which is gone afterwards; returns it, to make sure that it went nowhere else.
fn items(built: &Path, work: &Path, dir: &Path) -> Result<Vec<u8>, String> {
    let failed = |e: std::io::Error| format!("{}: {e}", work.display());
    let clear = || match fs::remove_dir_all(work) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e)),
        _ => Ok(()),
    };
    clear()?;
    let made = signed_items(built, work, dir);
    clear()?;
    made
}

fn signed_items(built: &Path, work: &Path, dir: &Path) -> Result<Vec<u8>, String> {
    let failed = |e: std::io::Error| format!("the example items: {e}");
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    quiet(&text(built.join("examples/items.exe")), &[&text(work.to_owned())])?;
    let (civbb, key) = (text(built.join("civbb.exe")), text(work.join("civbb-examples")));
    quiet(&civbb, &["keygen", &key])?;
    for entry in fs::read_dir(work).map_err(failed)? {
        let model = entry.map_err(failed)?.path();
        if model.extension().is_some_and(|e| e == "glb") {
            let (settings, name) = (text(model.with_extension("toml")), model.with_extension("civpkg"));
            let package = text(dir.join(name.file_name().unwrap_or_default()));
            let out = ["--item", &settings, "--key", &key, "-o", &package];
            quiet(&civbb, &[&["build", &text(model)][..], &out].concat())?;
        }
    }
    fs::copy(format!("{key}.pub"), dir.join("civbb-examples.pub")).map_err(failed)?;
    fs::read(&key).map_err(failed)
}

/// Builds the Khronos OpenXR loader (Apache-2.0 OR MIT) from the sources that the crate `openxr-sys` carries, in `work`: no
/// download, no CMake, and none of a runtime's own copies, which may not be ours to pass on.
fn openxr_loader(dependencies: &[Dependency], work: &Path, dll: &Path) -> Result<(), String> {
    let sys = dependencies.iter().find(|d| d.name == "openxr-sys");
    let sdk = sys.ok_or("no crate openxr-sys")?.dir.join("OpenXR-SDK");
    let mut cl = find_msvc_tools::find(TARGET, "cl.exe").ok_or("no MSVC compiler found")?;
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    cl.current_dir(work);
    cl.args(["/nologo", "/LD", "/MT", "/O2", "/EHsc", "/std:c++17", "/MP4"]);
    let defines = ["XRAPI_DLL_EXPORT", "XR_OS_WINDOWS", "XR_USE_PLATFORM_WIN32", "NOMINMAX"];
    cl.args(defines.map(|d| format!("/D{d}")));
    for dir in [
        "include",
        "src",
        "src/common",
        "src/loader",
        "src/external/jsoncpp/include",
    ] {
        cl.arg("/I").arg(sdk.join(dir));
    }
    cl.args(LOADER.iter().map(|file| sdk.join(file)));
    cl.args(["/link", "advapi32.lib"]);
    cl.arg(format!("/DEF:{}", sdk.join("src/loader/openxr-loader.def").display()));
    cl.arg(format!("/OUT:{}", dll.display()));
    cl.arg(format!("/IMPLIB:{}", work.join("openxr_loader.lib").display()));
    let out = cl.output().map_err(|e| format!("cl.exe: {e}"))?;
    if !out.status.success() {
        return Err(format!("the OpenXR loader: {}", String::from_utf8_lossy(&out.stdout)));
    }
    Ok(())
}

/// Fails if a file in `dir` names this user's directories or holds a private key: any in PEM, or `key`, as it is or in hex.
fn nothing_private(dir: &Path, key: &[u8]) -> Result<(), String> {
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    // What to call each, for the last two are not for the screen either.
    let mut secrets = vec![
        ("a private key".to_owned(), b"PRIVATE KEY-----\r\n".to_vec()),
        ("the examples' signing key".to_owned(), key.to_vec()),
        ("the examples' signing key in hex".to_owned(), hex.into_bytes()),
    ];
    for path in [
        std::env::var("USERPROFILE").unwrap_or_default(),
        root().to_string_lossy().into_owned(),
    ] {
        if !path.is_empty() {
            let both = [path.replace('/', "\\"), path.replace('\\', "/")];
            secrets.extend(both.map(|p| (p.clone(), p.into_bytes())));
        }
    }
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            if let Some((what, _)) = secrets.iter().find(|(_, s)| contains(&bytes, s)) {
                return Err(format!("{} contains {what}", path.display()));
            }
        }
    }
    Ok(())
}

/// Whether `text` occurs in `bytes`, in capitals or not.
fn contains(bytes: &[u8], text: &[u8]) -> bool {
    let first = text[0].to_ascii_lowercase();
    (bytes.windows(text.len())).any(|w| w[0].to_ascii_lowercase() == first && w.eq_ignore_ascii_case(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signing_key_does_not_get_into_the_zip() {
        let dir = std::env::temp_dir().join(format!("civbb-pack-{}", std::process::id()));
        let inner = dir.join("shared/items");
        fs::create_dir_all(&inner).unwrap();
        let key: Vec<u8> = (100..132).collect();
        fs::write(inner.join("a.pub"), "00".repeat(32)).unwrap();
        assert_eq!(nothing_private(&dir, &key), Ok(()));
        let hex: String = key.iter().map(|b| format!("{b:02X}")).collect();
        for leaked in [key.clone(), [b"head", &key[..], b"tail"].concat(), hex.into_bytes()] {
            fs::write(inner.join("leak"), leaked).unwrap();
            assert!(nothing_private(&dir, &key).is_err());
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
