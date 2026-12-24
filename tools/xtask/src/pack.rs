//! `cargo xtask pack`: the zip that people without build tools start CIVBB from (#257, ADR 0181): client, node, OpenXR
//! loader, start scripts, a one-page guide and the third-party notices.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::notices::{self, Dependency};
use crate::{quiet, root};

const TARGET: &str = "x86_64-pc-windows-msvc";
const PROGRAMS: [&str; 2] = ["civbb-client", "civbb-node"];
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
    let dependencies = notices::dependencies(&PROGRAMS, TARGET)?;
    let target = root().join("target");
    let built = build(&target)?;

    let out = target.join("pack");
    let dir = out.join("CIVBB");
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(error)?;
    }
    let licences = dir.join("licences");
    fs::create_dir_all(&licences).map_err(error)?;
    fs::create_dir_all(dir.join("shared")).map_err(error)?;
    for program in PROGRAMS {
        let file = format!("{program}.exe");
        fs::copy(built.join(&file), dir.join(&file)).map_err(|e| format!("{file}: {e}"))?;
    }
    openxr_loader(
        &dependencies,
        &target.join("openxr-loader"),
        &dir.join("openxr_loader.dll"),
    )?;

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

    nothing_private(&dir)?;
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

/// Builds both programs and returns where they are. They need no C++ runtime installed, and name no directory of this
/// PC. A target directory of their own keeps these flags from rebuilding everybody's release build.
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
    eprintln!("xtask: building {} in release", PROGRAMS.join(" and "));
    let status = Command::new("cargo")
        .args(["build", "--release", "--quiet", "--target", TARGET, "--target-dir"])
        .arg(&target)
        .args(["-p", PROGRAMS[0], "-p", PROGRAMS[1]])
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
        .current_dir(crate::root())
        .status()
        .map_err(|e| format!("cargo: {e}"))?;
    status.success().then_some(()).ok_or("the release build failed")?;
    Ok(target.join(TARGET).join("release"))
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

/// Fails if a file in `dir` names this user's directories or holds a private key.
fn nothing_private(dir: &Path) -> Result<(), String> {
    let mut secrets = vec![String::from("PRIVATE KEY-----\r\n")];
    for path in [
        std::env::var("USERPROFILE").unwrap_or_default(),
        root().to_string_lossy().into_owned(),
    ] {
        if !path.is_empty() {
            secrets.extend([path.replace('/', "\\"), path.replace('\\', "/")]);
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
            if let Some(secret) = secrets.iter().find(|s| contains(&bytes, s.as_bytes())) {
                return Err(format!("{} contains {secret:?}", path.display()));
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
