//! Other players' avatars from the hub (ADR 0210): what the cache lacks is downloaded, checked like a file from anybody, and kept
//! in the cache under its content id.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use civbb_format::VerifyingKey;
use civbb_hub_client::{Error, Hub};
use civbb_protocol::AvatarId;

use super::remote::{Loader, hex};
use crate::package::{self, Handle};

/// Downloads at once.
const DOWNLOADS: usize = 4;
/// How often something is asked of a hub that does not answer.
const TRIES: u32 = 3;
/// The longest wait before asking again, whatever the hub says.
const LONGEST: Duration = Duration::from_secs(20);

/// Threads that wait for the hub, so that those of the I/O pool have the packages that are here to load.
fn downloads() -> &'static TaskPool {
    static POOL: OnceLock<TaskPool> = OnceLock::new();
    POOL.get_or_init(|| {
        (TaskPoolBuilder::new().num_threads(DOWNLOADS))
            .thread_name("civbb download".into())
            .build()
    })
}

/// Finds avatars among the packages in the folder `cache`, as [`package::finder`] does, and at `hub`, whose key it trusts beside
/// `keys`.
pub fn loader(cache: PathBuf, keys: Vec<VerifyingKey>, hub: Arc<Hub>) -> Loader {
    Box::new(move |id| {
        let (cache, mut keys, hub) = (cache.clone(), keys.clone(), hub.clone());
        Some(downloads().spawn(async move {
            // Without it, what other keys signed can still be shown.
            let hubs = patiently(|| hub.package_key());
            keys.extend(hubs.as_ref().ok());
            if let Some(path) = package::find_package(&cache, id) {
                let (keys, shown) = (keys.clone(), path.clone());
                match package::spawn(move || load(&read(&path)?, &keys, id)).await {
                    Ok(package) => return Ok(package),
                    // Damaged, or signed by somebody unknown: the hub's may be better.
                    Err(e) => eprintln!("civbb-client: {}: {e}", shown.display()),
                }
            }
            hubs.map_err(|e| e.to_string())?;
            let bytes = patiently(|| hub.download(&hex(id))).map_err(|e| e.to_string())?;
            package::spawn(move || {
                let package = load(&bytes, &keys, id)?;
                if let Err(e) = keep(&cache, id, &bytes) {
                    eprintln!("civbb-client: {} keeps no avatars: {e}", cache.display());
                }
                Ok(package)
            })
            .await
        }))
    })
}

/// Asks the hub again if that may help.
fn patiently<T>(ask: impl Fn() -> Result<T, Error>) -> Result<T, Error> {
    let mut tries = 1;
    loop {
        let answer = ask();
        let Some(wait) = answer.as_ref().err().and_then(Error::again).filter(|_| tries < TRIES) else {
            return answer;
        };
        std::thread::sleep(wait.min(LONGEST));
        tries += 1;
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| e.to_string())
}

/// The avatar in `bytes`, if a key of `keys` signed it and it is the one asked for.
fn load(bytes: &[u8], keys: &[VerifyingKey], id: AvatarId) -> Result<Handle, String> {
    let package = package::load_bytes(bytes, keys)?;
    match package.content == Some(id) {
        true => Ok(package),
        false => Err("it is another avatar".into()),
    }
}

/// Puts a package into the cache: under another name first, so that nobody finds half of it.
fn keep(cache: &Path, id: AvatarId, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(cache)?;
    let part = cache.join(format!("{}.{}.part", hex(id), std::process::id()));
    let kept =
        std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, cache.join(format!("{}.civpkg", hex(id)))));
    if kept.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    kept
}
