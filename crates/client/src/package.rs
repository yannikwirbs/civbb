//! Packages as shared handles: a verified avatar, its compiled model and decoded textures, loaded on the I/O pool
//! and shared by every island showing it (design doc §5 "Streaming / IO", ADR 0104).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use bevy_tasks::{IoTaskPool, Task, TaskPoolBuilder};
use civbb_audio::clip::Clip;
use civbb_format::audio::{OpusClip, check_clips};
use civbb_format::package::{ContentKind, Header, MAX_HEAD, PackageError, Platform};
use civbb_format::{BlobId, Caps, Document, FORMAT_VERSION, ReadLimits, VerifyingKey, validate};
use civbb_protocol::AvatarId;
use civbb_protocol::thing::MAX_ITEMS;
use civbb_script_host::Limits;

use crate::cache::{InUse, LIMIT};
use crate::island::Model;
use crate::net::remote::{Loader, hex};
use crate::unpacked::{Fresh, Unpacked, textures};
use crate::view::TextureImage;

/// A loaded package, shared by every island that shows it; it lives as long as its last handle.
pub type Handle = Arc<Package>;

/// A package's avatar ready to show: validated, compiled once, textures decoded.
pub struct Package {
    /// Unique in the process: the render thread keys its uploads by it.
    pub id: u64,
    /// The package's content id ([`civbb_format::Package::id`]), when it has one: others find the avatar by it.
    pub content: Option<AvatarId>,
    /// The avatar, validated.
    pub avatar: Document,
    /// Its systems compiled once; islands share it.
    pub model: Arc<Model>,
    /// Its decoded textures, kept for the next upload after its last island left (ADR 0163).
    pub textures: Vec<Option<TextureImage>>,
    /// A world's scripts, run while it is shown (ADR 0281).
    pub scripts: Option<Module>,
    /// Keeps its file in the cache from the hub while it is in use (ADR 0221).
    pub(crate) kept: OnceLock<InUse>,
}

/// A world's compiled scripts and what may run them.
pub struct Module {
    /// The Wasm module, the blob the world's document names. Untrusted.
    pub bytes: Vec<u8>,
    /// Where its machine code is kept: a folder of the user's own, never one holding anything from the network.
    pub cache: Option<PathBuf>,
    /// What it may use.
    pub limits: Limits,
}

impl Package {
    /// A handle on a validated `avatar` with its decoded `textures`.
    pub fn new(avatar: Document, textures: Vec<Option<TextureImage>>) -> Handle {
        Self::named(avatar, textures, None)
    }

    /// [`Package::new`] for the package with content id `content`.
    pub fn named(avatar: Document, textures: Vec<Option<TextureImage>>, content: Option<AvatarId>) -> Handle {
        Self::sounding(avatar, textures, Vec::new(), content)
    }

    /// [`Package::named`] with the avatar's audio clips.
    pub fn sounding(
        avatar: Document,
        textures: Vec<Option<TextureImage>>,
        clips: Vec<Arc<Clip>>,
        content: Option<AvatarId>,
    ) -> Handle {
        Arc::new(Self::build(avatar, textures, clips, content, None))
    }

    /// A handle on a validated `world` that `module` moves.
    pub fn scripted(world: Document, textures: Vec<Option<TextureImage>>, module: Module) -> Handle {
        Arc::new(Self::build(world, textures, Vec::new(), None, Some(module)))
    }

    fn build(
        avatar: Document,
        textures: Vec<Option<TextureImage>>,
        clips: Vec<Arc<Clip>>,
        content: Option<AvatarId>,
        scripts: Option<Module>,
    ) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            content,
            model: Arc::new(Model::new(&avatar).with_clips(clips)),
            avatar,
            textures,
            scripts,
            kept: OnceLock::new(),
        }
    }
}

/// The I/O pool: a quarter of the logical cores, at least one thread.
fn pool() -> &'static IoTaskPool {
    IoTaskPool::get_or_init(|| {
        let n = std::thread::available_parallelism().map_or(1, |n| n.get() / 4).max(1);
        TaskPoolBuilder::new()
            .num_threads(n)
            .thread_name("civbb io".into())
            .build()
    })
}

/// Lets go of `package` on the I/O pool: freeing a hundred megabytes of textures takes several frames' time.
pub fn free(package: Handle) {
    pool().spawn(async move { drop(package) }).detach();
}

/// Finds out on the I/O pool where the postures of `package` have its eyes, before it is the player's own.
pub(crate) fn measure(package: &Handle) {
    let package = Handle::clone(package);
    pool()
        .spawn(async move {
            package.model.leans();
        })
        .detach();
}

/// Runs `load` on the I/O pool; poll the task between frames. A panic in it is an error like any other: one package a
/// decoder cannot take must not end the client.
pub fn spawn<T: Send + 'static>(load: impl FnOnce() -> Result<T, String> + Send + 'static) -> Task<Result<T, String>> {
    pool().spawn(async move {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(load))
            .unwrap_or_else(|_| Err("the package made the loader panic".into()))
    })
}

/// The content id of a generated `document` (`civbb_corpus`): that of a package holding only it, built by this
/// build's format version, so every client of one build agrees on it.
pub fn generated_id(document: &Document) -> AvatarId {
    let header = Header {
        format_version: FORMAT_VERSION,
        compiler: "civbb-corpus".into(),
        kind: ContentKind::Avatar,
        platform: Platform::Desktop,
        root: BlobId([0; 32]),
        cost: None,
    };
    let package = civbb_format::Package {
        header,
        blobs: Default::default(),
    };
    AvatarId(package.with_document(document).id().0)
}

/// The public keys in the file `path`, one per line in hex, as `civbb keygen` writes them: whom this client trusts to
/// sign packages. A signing key is refused, so that nobody hands one out to show an avatar (ADR 0152).
pub fn trusted_keys(path: &Path) -> Result<Vec<VerifyingKey>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() == 32 {
        return Err(format!(
            "{0}: this is a secret signing key; pass its public key, {0}.pub",
            path.display()
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{}: not a public key file", path.display()))?;
    let keys: Vec<VerifyingKey> = (text.lines().map(str::trim).filter(|l| !l.is_empty()))
        .map(|l| public_key(l).ok_or_else(|| format!("{}: not a public key: {l}", path.display())))
        .collect::<Result<_, _>>()?;
    if keys.is_empty() {
        return Err(format!("{}: no public key", path.display()));
    }
    Ok(keys)
}

/// The Ed25519 public key written as 64 hex digits.
fn public_key(hex: &str) -> Option<VerifyingKey> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    VerifyingKey::from_bytes(&bytes).ok()
}

/// Reads, verifies and validates a package signed by one of the public keys in the file `keys`, and decodes its
/// textures.
#[allow(clippy::type_complexity)]
pub fn read(path: &Path, keys: &Path) -> Result<(Document, Vec<Option<TextureImage>>), String> {
    read_named(path, keys).map(|(_, avatar, textures, _)| (avatar, textures))
}

/// An avatar's audio clips, still encoded. One whose clips fail the checks is silent, with a line saying why; so are
/// packages built without the compiler's stages, which hold WAV files.
fn clips(avatar: &Document, package: &civbb_format::Package) -> Vec<Arc<Clip>> {
    let blob = |id| package.blob(id);
    if let Err(e) = check_clips(&avatar.audio, &Caps::of(avatar.kind()), blob) {
        eprintln!("civbb-client: {} is silent: {e}", avatar.name);
        return Vec::new();
    }
    (avatar.audio.clips.iter())
        .filter_map(|c| OpusClip::parse(blob(c.blob)?).ok())
        .map(|c| Arc::new(Clip::new(c.channels, c.pre_skip, c.samples, c.packets())))
        .collect()
}

/// [`read`], with the package's content id first and the avatar's audio clips last.
#[allow(clippy::type_complexity)]
pub fn read_named(
    path: &Path,
    keys: &Path,
) -> Result<(AvatarId, Document, Vec<Option<TextureImage>>, Vec<Arc<Clip>>), String> {
    read_file(path, keys, None).map(|r| (r.id, r.avatar, r.textures, r.clips))
}

/// What a package holds, read, checked and decoded.
struct Contents {
    id: AvatarId,
    avatar: Document,
    textures: Vec<Option<TextureImage>>,
    clips: Vec<Arc<Clip>>,
    /// The textures that `unpacked` may keep.
    fresh: Vec<Fresh>,
    /// A world's compiled scripts.
    module: Option<Vec<u8>>,
}

/// The avatar in the file `path`; textures that `unpacked` has are not transcoded.
fn read_file(path: &Path, keys: &Path, unpacked: Option<&Unpacked>) -> Result<Contents, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read_bytes(&bytes, &trusted_keys(keys)?, ContentKind::Avatar, unpacked)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// [`read_file`] for a package in memory that holds a `kind`, signed by one of `keys`.
fn read_bytes(
    bytes: &[u8],
    keys: &[VerifyingKey],
    kind: ContentKind,
    unpacked: Option<&Unpacked>,
) -> Result<Contents, String> {
    let limits = ReadLimits::of(kind);
    let pkg = (keys.iter())
        .map(|key| civbb_format::Package::decode_verified(bytes, key, &limits))
        .find(|r| !matches!(r, Err(PackageError::BadSignature)))
        .unwrap_or(Err(PackageError::BadSignature))
        .map_err(|e| e.to_string())?;
    if pkg.header.kind != kind {
        let a = |kind| if kind == ContentKind::World { "a" } else { "an" };
        let held = pkg.header.kind;
        return Err(format!("it holds {} {held}, not {} {kind}", a(held), a(kind)));
    }
    let avatar = pkg.document(&limits).map_err(|e| e.to_string())?;
    validate(&avatar, &Caps::of(kind), |id| pkg.blob(id).is_some()).map_err(|errors| {
        let list: Vec<String> = errors.iter().map(ToString::to_string).collect();
        format!("invalid {kind}: {}", list.join("; "))
    })?;
    let (textures, fresh) = textures(unpacked, &avatar, |id| pkg.blob(id));
    let clips = clips(&avatar, &pkg);
    let module = avatar.world().and_then(|w| w.scripts.as_ref());
    let module = module.and_then(|s| pkg.blob(s.module)).map(<[u8]>::to_vec);
    Ok(Contents {
        id: AvatarId(pkg.id().0),
        avatar,
        textures,
        clips,
        fresh,
        module,
    })
}

/// The package with content id `id` in `dir`, whatever its file is called: packages are handed on by hand and keep the
/// names people gave them (ADR 0181).
pub(crate) fn find_package(dir: &Path, id: AvatarId) -> Option<PathBuf> {
    let named = dir.join(format!("{}.civpkg", hex(id)));
    if named.is_file() {
        return Some(named);
    }
    let head = MAX_HEAD as u64;
    let is_it = |path: &PathBuf| {
        let mut bytes = Vec::new();
        path.extension().is_some_and(|e| e == "civpkg")
            && (std::fs::File::open(path).and_then(|f| f.take(head).read_to_end(&mut bytes))).is_ok()
            && civbb_format::Package::peek_id(&bytes).is_ok_and(|found| found.0 == id.0)
    };
    (std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path())).find(is_it)
}

/// Loads the package at `path`, signed by a key in the file `key`, for the viewer: built-in locomotion and proxy substitutes added (ADR 0108; parity and
/// `measure` show packages as built), meshes at LOD `lod`; copied into `cache` under its content id (ADR 0141), where its
/// textures are kept unpacked too (ADR 0252).
pub fn load_avatar(path: &Path, key: &Path, lod: usize, cache: Option<&Path>) -> Result<Handle, String> {
    let unpacked = cache.map(|dir| Unpacked::new(dir, LIMIT));
    let read = read_file(path, key, unpacked.as_deref())?;
    let id = read.id;
    if let Some(dir) = cache.filter(|dir| find_package(dir, id).is_none()) {
        let cached = dir.join(format!("{}.civpkg", hex(id)));
        (std::fs::create_dir_all(dir).and_then(|_| std::fs::copy(path, &cached)))
            .map_err(|e| format!("{}: {e}", cached.display()))?;
    }
    let package = shown(read, lod, unpacked.as_ref());
    // Here it stops no frame: this is how the player's own avatar comes.
    package.model.leans();
    Ok(package)
}

/// [`load_avatar`] for a package in memory, signed by one of `keys`: another player's avatar.
pub(crate) fn load_bytes(
    bytes: &[u8],
    keys: &[VerifyingKey],
    unpacked: Option<&Arc<Unpacked>>,
) -> Result<Handle, String> {
    let read = read_bytes(bytes, keys, ContentKind::Avatar, unpacked.map(Arc::as_ref))?;
    Ok(shown(read, 0, unpacked))
}

/// Loads the item (ADR 0217) in the package at `path`, signed by a key in the file `keys`; an avatar is refused.
pub fn load_item(path: &Path, keys: &Path) -> Result<Handle, String> {
    let failed = |e: String| format!("{}: {e}", path.display());
    let bytes = std::fs::read(path).map_err(|e| failed(e.to_string()))?;
    let keys = trusted_keys(keys)?;
    let item = read_bytes(&bytes, &keys, ContentKind::Item, None).map_err(failed)?;
    Ok(Package::sounding(item.avatar, item.textures, item.clips, Some(item.id)))
}

/// Loads the world (ADR 0284) in the package at `path`, signed by a key in the file `keys`; its scripts' machine code is
/// kept in the folder `cache`.
pub fn load_world(path: &Path, keys: &Path, cache: Option<PathBuf>) -> Result<Handle, String> {
    let failed = |e: String| format!("{}: {e}", path.display());
    let bytes = std::fs::read(path).map_err(|e| failed(e.to_string()))?;
    let keys = trusted_keys(keys)?;
    let world = read_bytes(&bytes, &keys, ContentKind::World, None).map_err(failed)?;
    let scripts = world.module.map(|bytes| Module {
        bytes,
        cache,
        limits: Limits::default(),
    });
    let package = Package::build(world.avatar, world.textures, world.clips, Some(world.id), scripts);
    Ok(Arc::new(package))
}

/// Finds items among the packages in `dir` signed by a key in the file `keys`, as [`load_item`] loads them.
pub fn item_finder(dir: PathBuf, keys: PathBuf) -> Loader {
    Box::new(move |id| {
        let (dir, keys) = (dir.clone(), keys.clone());
        // The folder is searched there too: a node may name many at once.
        Some(spawn(move || {
            let path = find_package(&dir, id).ok_or_else(|| format!("not in {}", dir.display()))?;
            load_item(&path, &keys)
        }))
    })
}

/// Packages' content ids and the names they have for themselves.
pub type Named = Vec<(AvatarId, String)>;

/// The items in `dir` that [`load_item`] takes, by their files' names, each under its own; a line on stderr for every other
/// package there.
pub fn items_in(dir: &Path, keys: &Path) -> Result<Named, String> {
    let files = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = (files.flatten().map(|f| f.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "civpkg"))
        .collect();
    paths.sort();
    let mut items = Vec::new();
    for path in paths {
        if items.len() == MAX_ITEMS {
            eprintln!("civbb-client: {}: more than {MAX_ITEMS} items", path.display());
            break;
        }
        match load_item(&path, keys) {
            Ok(item) => items.extend(item.content.map(|id| (id, item.avatar.name.clone()))),
            Err(e) => eprintln!("civbb-client: {e}"),
        }
    }
    Ok(items)
}

/// The handle on an avatar as the viewer shows it; then `unpacked` keeps what it lacked.
fn shown(read: Contents, lod: usize, unpacked: Option<&Arc<Unpacked>>) -> Handle {
    let Contents {
        id,
        mut avatar,
        textures,
        clips,
        fresh,
        module: _,
    } = read;
    civbb_anim::defaults::apply(&mut avatar);
    if lod > 0 {
        avatar.meshes = avatar.meshes.iter().map(|m| m.level(lod)).collect();
        let triangles: usize = avatar.meshes.iter().map(|m| m.indices.len() / 3).sum();
        println!("{}: LOD {lod}, {triangles} triangles", avatar.name);
    }
    let package = Package::sounding(avatar, textures, clips, Some(id));
    if let Some(unpacked) = unpacked {
        unpacked.keep_later(package.clone(), fresh);
    }
    package
}

/// Finds other players' avatars among the packages in `dir` signed by a key in the file `key`, as [`load_avatar`] loads them;
/// their textures are kept unpacked there.
pub fn finder(dir: PathBuf, key: PathBuf) -> Loader {
    let unpacked = Unpacked::new(&dir, LIMIT);
    Box::new(move |id| {
        let (key, unpacked) = (key.clone(), unpacked.clone());
        find_package(&dir, id).map(|path| {
            spawn(move || {
                let read = read_file(&path, &key, Some(&unpacked))?;
                Ok(shown(read, 0, Some(&unpacked)))
            })
        })
    })
}
