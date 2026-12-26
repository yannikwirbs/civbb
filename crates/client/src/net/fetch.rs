//! Other players' avatars from the hub (ADR 0210): what the cache lacks is downloaded, checked like a file from anybody, shown,
//! and then kept in the cache.

mod cache;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use civbb_format::VerifyingKey;
use civbb_hub_client::{Error, Hub};
use civbb_protocol::AvatarId;

use self::cache::Cache;
pub(crate) use self::cache::InUse;
pub use self::cache::LIMIT;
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

/// The thread that writes and deletes in the cache, one after the other, while the avatars are shown already.
fn disk() -> &'static TaskPool {
    static POOL: OnceLock<TaskPool> = OnceLock::new();
    POOL.get_or_init(|| {
        (TaskPoolBuilder::new().num_threads(1))
            .thread_name("civbb cache".into())
            .build()
    })
}

/// Finds avatars among those kept from the hub, `limit` bytes at most, and among the packages people put into the folder `cache`,
/// as [`package::finder`] does, else at `hub`, whose key it trusts beside `keys`.
pub fn loader(cache: PathBuf, limit: u64, keys: Vec<VerifyingKey>, hub: Arc<Hub>) -> Loader {
    let kept = Arc::new(Cache::new(&cache, limit));
    let start = kept.clone();
    disk().spawn(async move { start.make_room(0) }).detach();
    Box::new(move |id| {
        let (cache, kept, mut keys, hub) = (cache.clone(), kept.clone(), keys.clone(), hub.clone());
        Some(downloads().spawn(async move {
            // Without it, what other keys signed can still be shown.
            let hubs = patiently(|| hub.package_key());
            keys.extend(hubs.as_ref().ok());
            let (from, trusted) = (kept.clone(), keys.clone());
            let here = package::spawn(move || {
                let (bytes, in_use) = from.read(id).ok_or("it is not kept")?;
                // Damaged, or from another hub: this one's takes its place.
                let package =
                    load(&bytes, &trusted, id).inspect_err(|e| eprintln!("civbb-client: kept {}: {e}", hex(id)))?;
                let _ = package.kept.set(in_use);
                Ok(package)
            });
            if let Ok(package) = here.await {
                return Ok(package);
            }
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
                let shown = package.clone();
                let write = async move {
                    match kept.write(id, &bytes) {
                        Ok(in_use) => drop(in_use.map(|kept| shown.kept.set(kept))),
                        Err(e) => eprintln!("civbb-client: {} keeps no avatars: {e}", cache.display()),
                    }
                };
                disk().spawn(write).detach();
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
