//! `civbb`: build, validate and inspect packages of avatars and items from the command line (design doc §9, creator tooling).

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use civbb_format::cost::{Measured, Parity};
use civbb_format::package::Platform;
use civbb_format::{Caps, Package, ReadLimits, SigningKey, validate};
use civbb_hub_client::{Hub, device_key};
use civbb_pipeline::gltf_import::dir_resolver;
use civbb_pipeline::{Imported, Limits, compile, import, item, package, stats, world};

const USAGE: &str = "usage:
  civbb keygen <key-file>
  civbb build <source.gltf|.glb|.vrm> --key <key-file> [-o <out.civpkg>] [--quest] [--texture-cache <dir>]
      [--report <r.json> [--measure] | --unstaged]
  civbb build <model.gltf|.glb> --item <settings.toml> --key <key-file> [-o <out.civpkg>] [--quest]
  civbb build <model.gltf|.glb> --world <settings.toml> --key <key-file> [-o <out.civpkg>] [--quest]
  civbb validate <package.civpkg> --key <key-file>
  civbb inspect <source or package.civpkg> [--key <key-file>]
  civbb upload <package.civpkg> --hub <https://...> --account <key-file>
  civbb uploads --hub <https://...> --account <key-file>
  civbb remove <id> --hub <https://...> --account <key-file>

A key file holds a 32-byte Ed25519 seed: keep it secret. keygen and build write its public key next to it, as
<key-file>.pub; `civbb-client` and other people verify packages with that one.
--report writes the per-avatar report as JSON and, next to it, Markdown (`r.md`); --measure adds CPU and GPU
times from `civbb-client measure`, which must sit next to `civbb` and be a release build, and FLIP parity of the
compiled avatar against the import before any stage from `civbb-client parity`, with images of the rest state and
of every state that is not green in `r.parity/`. --unstaged packages the import without any compiler stage
(the parity reference; ADR 0048). --texture-cache reads and writes encoded textures in <dir>, for reruns
(the package is the same with or without it; ADR 0097).
--item makes a thing to hold of a plain model in metres, its front towards +Z. The settings, distances and directions in the
model's space:
  name = \"Torch\"
  [grip]                      # the right hand; the left is its mirror. Without it: from the side, thumb up
  wrist = [0.0, 0.1, -0.08]   # where the wrist is; the palm's middle is 6 cm further along the fingers
  fingers = [0.0, 0.0, 1.0]   # where straight fingers point
  back = [-1.0, 0.0, 0.0]     # where the back of the hand looks
--world makes a world of a plain model in metres. Nodes keep their numbers in the file; with a module or a node named by
number, they have to come after their parents, under one root. The settings:
  name = \"Test world\"
  scripts = \"turntable.wasm\"  # a compiled module beside the settings; optional
  spawn = \"Start\"             # where players start and, along its +Z, look; optional, else the origin
  [rules]
  flight = true
  eye_height = [0.5, 2.0]     # lowest and highest, in metres
  [[stations]]
  seat = \"Seat\"               # a node by its name, or by its number in the file
  exit = 7
  seated = true               # the default
upload sends a package to a hub, for the account whose key --account holds. The hub checks it, signs it with its own key, and
gives it to everybody there who meets the avatar (ADR 0210). uploads lists the account's packages with their ids; remove takes
one back. An account's key is another file than the one that signs packages.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Usage) => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
        Err(Error::Failed(e)) => {
            eprintln!("civbb: {e}");
            ExitCode::FAILURE
        }
    }
}

enum Error {
    Usage,
    Failed(String),
}

impl From<String> for Error {
    fn from(s: String) -> Self {
        Self::Failed(s)
    }
}

/// Parsed arguments: one positional input plus options.
struct Args {
    input: PathBuf,
    key: Option<PathBuf>,
    out: Option<PathBuf>,
    quest: bool,
    report: Option<PathBuf>,
    measure: bool,
    unstaged: bool,
    texture_cache: Option<PathBuf>,
    item: Option<PathBuf>,
    world: Option<PathBuf>,
    hub: Option<String>,
    account: Option<PathBuf>,
}

fn parse(rest: &[String]) -> Result<Args, Error> {
    let mut a = Args {
        input: PathBuf::new(),
        key: None,
        out: None,
        quest: false,
        report: None,
        measure: false,
        unstaged: false,
        texture_cache: None,
        item: None,
        world: None,
        hub: None,
        account: None,
    };
    let mut input = None;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--key" => a.key = Some(it.next().ok_or(Error::Usage)?.into()),
            "-o" => a.out = Some(it.next().ok_or(Error::Usage)?.into()),
            "--quest" => a.quest = true,
            "--report" => a.report = Some(it.next().ok_or(Error::Usage)?.into()),
            "--measure" => a.measure = true,
            "--unstaged" => a.unstaged = true,
            "--texture-cache" => a.texture_cache = Some(it.next().ok_or(Error::Usage)?.into()),
            "--item" => a.item = Some(it.next().ok_or(Error::Usage)?.into()),
            "--world" => a.world = Some(it.next().ok_or(Error::Usage)?.into()),
            "--hub" => a.hub = Some(it.next().ok_or(Error::Usage)?.clone()),
            "--account" => a.account = Some(it.next().ok_or(Error::Usage)?.into()),
            s if s.starts_with('-') || input.is_some() => return Err(Error::Usage),
            s => input = Some(PathBuf::from(s)),
        }
    }
    a.input = input.ok_or(Error::Usage)?;
    // What measures an avatar has no hand to put an item in, and no ground for a world.
    let not_an_avatar = a.item.is_some() || a.world.is_some();
    if (a.measure && (a.report.is_none() || not_an_avatar))
        || (a.unstaged && a.report.is_some())
        || (a.item.is_some() && a.world.is_some())
    {
        return Err(Error::Usage);
    }
    Ok(a)
}

fn run(args: &[String]) -> Result<(), Error> {
    let (cmd, rest) = args.split_first().ok_or(Error::Usage)?;
    if cmd == "uploads" {
        // The one command without an input.
        let a = parse(&[&["".to_owned()], rest].concat())?;
        return uploads(&hub(&a)?);
    }
    let a = parse(rest)?;
    match cmd.as_str() {
        "keygen" => keygen(&a.input),
        "build" => {
            let key_path = a.key.as_deref().ok_or(Error::Usage)?;
            let key = read_key(key_path)?;
            let public_path = write_public(key_path, &key)?;
            let platform = if a.quest { Platform::Quest } else { Platform::Desktop };
            let imported = match (&a.item, &a.world) {
                (Some(settings), _) => import_item(&a.input, settings)?,
                (_, Some(settings)) => import_world(&a.input, settings)?,
                _ => import_file(&a.input)?,
            };
            let out = a.out.unwrap_or_else(|| a.input.with_extension("civpkg"));
            if a.unstaged {
                let bytes = package(imported, platform).encode_signed(&key);
                fs::write(&out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
                println!("wrote {} ({} bytes, no compiler stage)", out.display(), bytes.len());
                return Ok(());
            }
            // The parity reference: the import packaged without any compiler stage (ADR 0033).
            let source = a.measure.then(|| {
                let copy = Imported {
                    avatar: imported.avatar.clone(),
                    blobs: imported.blobs.clone(),
                    warnings: Vec::new(),
                    numbering: Default::default(),
                    scripted: imported.scripted.clone(),
                };
                package(copy, platform).encode_signed(&key)
            });
            let (bytes, mut report) = compile(imported, platform, &key, a.texture_cache.as_deref(), |l| {
                println!("{l}")
            })?;
            if a.item.is_some() || a.world.is_some() {
                // The stages may add to what the import found small enough.
                check_package(&bytes, &key)?;
            }
            fs::write(&out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
            println!("wrote {} ({} bytes)", out.display(), bytes.len());
            if let Some(path) = a.report {
                if let Some(source) = source {
                    report.timings = Some(measure(&out, &public_path)?);
                    let reference = out.with_extension("source.civpkg");
                    fs::write(&reference, source).map_err(|e| format!("{}: {e}", reference.display()))?;
                    let images = path.with_extension("parity");
                    let parity = parity(&reference, &out, &public_path, &images);
                    let _ = fs::remove_file(&reference);
                    report.parity = parity?;
                }
                let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
                fs::write(&path, json + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
                let md = path.with_extension("md");
                fs::write(&md, report.markdown()).map_err(|e| format!("{}: {e}", md.display()))?;
                println!("wrote {} and {}", path.display(), md.display());
            }
            Ok(())
        }
        "validate" => {
            let key = read_key(a.key.as_deref().ok_or(Error::Usage)?)?;
            let pkg = read_package(&a.input, &key)?;
            let avatar = pkg.document(&ReadLimits::default()).map_err(|e| e.to_string())?;
            civbb_format::audio::check_clips(&avatar.audio, &Caps::of(avatar.kind()), |id| pkg.blob(id))?;
            println!(
                "ok: {} blobs, signed by this key, {} valid",
                pkg.blobs.len(),
                avatar.kind()
            );
            Ok(())
        }
        "inspect" => {
            let (avatar, blobs) = if a.input.extension().is_some_and(|x| x == "civpkg") {
                let key = read_key(a.key.as_deref().ok_or(Error::Usage)?)?;
                let pkg = read_package(&a.input, &key)?;
                println!("compiler    {}", pkg.header.compiler);
                println!("platform    {:?}", pkg.header.platform);
                (
                    pkg.document(&ReadLimits::default()).map_err(|e| e.to_string())?,
                    pkg.blobs,
                )
            } else {
                let imported = import_file(&a.input)?;
                (imported.avatar, imported.blobs)
            };
            println!("name        {}", avatar.name);
            println!("{}", stats(&avatar, &blobs));
            Ok(())
        }
        "upload" => upload(&hub(&a)?, &a.input),
        "remove" => {
            let id = a.input.to_str().ok_or(Error::Usage)?;
            hub(&a)?.remove(id).map_err(|e| e.to_string())?;
            println!("removed {id}");
            Ok(())
        }
        _ => Err(Error::Usage),
    }
}

/// The hub and the account that the arguments name.
fn hub(a: &Args) -> Result<Hub, Error> {
    let (url, account) = a.hub.as_ref().zip(a.account.as_ref()).ok_or(Error::Usage)?;
    Ok(Hub::new(url, device_key(account)?)?)
}

fn upload(hub: &Hub, path: &Path) -> Result<(), Error> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let own = Package::peek_id(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("uploading {} ({} bytes)", path.display(), bytes.len());
    let stored = hub.upload(&bytes).map_err(|e| e.to_string())?;
    if stored.id != own.to_string() {
        return Err("the hub names the package otherwise than its content does"
            .to_owned()
            .into());
    }
    println!("the hub checked and signed it: {}", line(&stored));
    Ok(())
}

fn uploads(hub: &Hub) -> Result<(), Error> {
    let all = hub.packages().map_err(|e| e.to_string())?;
    all.iter().for_each(|p| println!("{}", line(p)));
    let bytes: u64 = all.iter().map(|p| p.bytes).sum();
    let outdated = match all.iter().filter(|p| p.outdated).count() {
        0 => String::new(),
        n => format!(", {n} outdated"),
    };
    println!("{} packages, {bytes} bytes{outdated}", all.len());
    Ok(())
}

/// One package; its name could hold anything.
fn line(p: &civbb_hub_client::Package) -> String {
    let outdated = if p.outdated {
        " outdated: build and upload it again"
    } else {
        ""
    };
    format!("{} {:?} ({}, {} bytes){outdated}", p.id, p.name, p.platform, p.bytes)
}

fn keygen(path: &Path) -> Result<(), Error> {
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).map_err(|e| format!("randomness: {e}"))?;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(&seed).map_err(|e| e.to_string())?;
    let public = write_public(path, &SigningKey::from_bytes(&seed))?;
    println!(
        "wrote {} (keep it secret) and its public key {}",
        path.display(),
        public.display()
    );
    Ok(())
}

/// Writes the public key of `key` in hex to `<path>.pub`, unless that file exists (it may list more keys), and
/// returns its path.
fn write_public(path: &Path, key: &SigningKey) -> Result<PathBuf, Error> {
    let mut public = path.as_os_str().to_owned();
    public.push(".pub");
    let public = PathBuf::from(public);
    if !public.exists() {
        let hex: String = (key.verifying_key().as_bytes().iter())
            .map(|b| format!("{b:02x}"))
            .collect();
        fs::write(&public, hex + "\n").map_err(|e| format!("{}: {e}", public.display()))?;
    }
    Ok(public)
}

/// Runs `civbb-client measure` on the written package; the client binary sits next to this one (ADR 0032).
fn measure(package: &Path, key: &Path) -> Result<Measured, Error> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let client = exe.with_file_name(format!("civbb-client{}", std::env::consts::EXE_SUFFIX));
    let output = std::process::Command::new(&client)
        .arg("measure")
        .arg(package)
        .arg("--key")
        .arg(key)
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("{}: {e}", client.display()))?;
    if !output.status.success() {
        return Err(format!("{} measure failed ({})", client.display(), output.status).into());
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("civbb-client measure output: {e}").into())
}

/// Runs `civbb-client parity` on the source and compiled packages, images into `images` (ADR 0033); `None` without
/// a Vulkan device.
fn parity(reference: &Path, test: &Path, key: &Path, images: &Path) -> Result<Option<Parity>, Error> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let client = exe.with_file_name(format!("civbb-client{}", std::env::consts::EXE_SUFFIX));
    let output = std::process::Command::new(&client)
        .arg("parity")
        .arg(reference)
        .arg(test)
        .arg("--key")
        .arg(key)
        .arg("--images")
        .arg(images)
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("{}: {e}", client.display()))?;
    if !output.status.success() {
        return Err(format!("{} parity failed ({})", client.display(), output.status).into());
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("civbb-client parity output: {e}").into())
}

fn read_key(path: &Path) -> Result<SigningKey, Error> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let seed: [u8; 32] = bytes
        .try_into()
        .map_err(|_| format!("{}: a key file holds exactly 32 bytes", path.display()))?;
    Ok(SigningKey::from_bytes(&seed))
}

/// The item that the model at `path` and the file `settings` make.
fn import_item(path: &Path, settings: &Path) -> Result<Imported, Error> {
    import_with(path, settings, item::Settings::parse, item::item)
}

/// The world that the model at `path` and the file `settings` make.
fn import_world(path: &Path, settings: &Path) -> Result<Imported, Error> {
    import_with(path, settings, world::Settings::parse, world::world)
}

/// What gives an import its role, by settings and the files beside them.
type Role<S> = fn(&mut Imported, &S, &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<(), String>;

fn import_with<S>(
    path: &Path,
    path_of_settings: &Path,
    parse: fn(&str) -> Result<S, String>,
    role: Role<S>,
) -> Result<Imported, Error> {
    let failed = |e: String| format!("{}: {e}", path_of_settings.display());
    let mut text = String::new();
    // One byte more than allowed is enough to be refused.
    (fs::File::open(path_of_settings).map(|f| f.take(item::MAX_SETTINGS as u64 + 1)))
        .and_then(|mut f| f.read_to_string(&mut text))
        .map_err(|e| failed(e.to_string()))?;
    let settings = parse(&text).map_err(failed)?;
    let mut imported = import_file(path)?;
    let warned = imported.warnings.len();
    let folder = path_of_settings.parent().unwrap_or(Path::new("."));
    let files = dir_resolver(folder, Limits::default().bytes);
    role(&mut imported, &settings, &files).map_err(|e| format!("{}: {e}", path.display()))?;
    imported.warnings[warned..]
        .iter()
        .for_each(|w| eprintln!("warning: {w}"));
    Ok(imported)
}

fn import_file(path: &Path) -> Result<Imported, Error> {
    let limits = Limits::default();
    let len = fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if len > limits.bytes as u64 {
        return Err(format!("{}: {len} bytes exceeds limit {}", path.display(), limits.bytes).into());
    }
    let start = std::time::Instant::now();
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let imported = import(&bytes, &limits, dir_resolver(dir, limits.bytes)).map_err(|e| e.to_string())?;
    for w in &imported.warnings {
        eprintln!("warning: {w}");
    }
    eprintln!("import seconds: {:.2}", start.elapsed().as_secs_f64());
    Ok(imported)
}

fn read_package(path: &Path, key: &SigningKey) -> Result<Package, Error> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    check_package(&bytes, key)
}

/// Reads a package signed by `key` with every check that a client makes, but for its textures' and clips' content.
fn check_package(bytes: &[u8], key: &SigningKey) -> Result<Package, Error> {
    let (_, kind) = Package::peek(bytes).map_err(|e| e.to_string())?;
    let limits = ReadLimits::of(kind);
    let pkg = Package::decode_verified(bytes, &key.verifying_key(), &limits).map_err(|e| e.to_string())?;
    let document = pkg.document(&limits).map_err(|e| e.to_string())?;
    validate(&document, &Caps::of(kind), |id| pkg.blob(id).is_some()).map_err(|errors| {
        let list: Vec<String> = errors.iter().map(ToString::to_string).collect();
        format!("invalid {kind}: {}", list.join("; "))
    })?;
    Ok(pkg)
}
