//! The hub's own client and the game's loader against a hub (#275, ADR 0210): one account uploads, another one's client finds the
//! avatar by its id, checks it and keeps it, up to a limit (ADR 0221).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy_tasks::block_on;
use civbb_client::net::fetch::{LIMIT, loader};
use civbb_client::package::Handle;
use civbb_format::{FORMAT_VERSION, Package, SigningKey};
use civbb_hub_client::{Error, Hub, Package as Stored};
use civbb_protocol::{AvatarId, hex};

use crate::client::{Device, Server};
use crate::packages::{built, png};

/// A hub that believes in its address, as real clients sign it.
pub fn start() -> Server {
    Server::start(|c| c.host.clear())
}

/// The client of a device whose key follows from `name`.
pub fn device(hub: &Server, name: &str) -> Hub {
    Hub::new(&format!("http://{}", hub.address), Device::new(name).key()).unwrap()
}

/// The client of a new account called `name`.
fn account(hub: &Server, name: &str) -> Hub {
    let client = device(hub, name);
    client.register(name, &hub.invite()).unwrap();
    client
}

/// An empty folder for the packages of a client.
struct Cache(PathBuf);

impl Cache {
    fn new(name: &str) -> Cache {
        let folder = std::env::temp_dir().join(format!("civbb-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Cache(folder)
    }

    fn files(&self) -> Vec<String> {
        let all = std::fs::read_dir(&self.0).unwrap();
        all.map(|f| f.unwrap().file_name().into_string().unwrap()).collect()
    }

    /// Where the package is kept.
    fn path(&self, id: &str) -> PathBuf {
        self.0.join(format!("from-hub/{id}.{FORMAT_VERSION}.fetched"))
    }

    /// Waits until the package is kept, which happens after it is shown; and until nobody uses it, if so.
    fn wait(&self, id: &str, unused: bool) -> PathBuf {
        let (path, start) = (self.path(id), Instant::now());
        while !File::open(&path).is_ok_and(|f| !unused || f.try_lock().is_ok()) {
            assert!(start.elapsed() < Duration::from_secs(20), "{}", path.display());
            std::thread::sleep(Duration::from_millis(5));
        }
        path
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn refused<T: std::fmt::Debug>(answer: Result<T, Error>) -> String {
    match answer {
        Err(Error::Refused { code, .. }) => code,
        other => panic!("{other:?}"),
    }
}

/// The avatar `id` as a client with this cache gets it.
fn load(cache: &Cache, hub: &Arc<Hub>, id: AvatarId) -> Result<Handle, String> {
    load_up_to(LIMIT, &cache.0, hub, id)
}

fn load_up_to(limit: u64, cache: &Path, hub: &Arc<Hub>, id: AvatarId) -> Result<Handle, String> {
    let load = loader(cache.into(), limit, Vec::new(), hub.clone());
    block_on(load(id).expect("it always tries"))
}

fn id(stored: &Stored) -> AvatarId {
    AvatarId(hex::array(&stored.id).unwrap())
}

#[test]
fn an_uploaded_avatar_is_found_by_its_id_and_kept() {
    let server = start();
    let anna = account(&server, "Anna");
    let ben = Arc::new(account(&server, "Ben"));
    let file = built(&[png(64, 1)]);
    let stored = anna.upload(&file).unwrap();
    let id = AvatarId(hex::array(&stored.id).unwrap());
    assert_eq!(id.0, Package::peek_id(&file).unwrap().0);
    assert_eq!(anna.packages().unwrap(), std::slice::from_ref(&stored));

    let cache = Cache::new("kept");
    let package = load(&cache, &ben, id).unwrap();
    assert_eq!((package.content, package.avatar.name.as_str()), (Some(id), "lean"));
    assert!(package.textures[0].is_some());
    drop(package);
    let kept = cache.wait(&stored.id, true);
    assert_eq!(cache.files(), ["from-hub"]);

    // From now on it is here, also when nobody has it at the hub any more.
    anna.remove(&stored.id).unwrap();
    assert_eq!(refused(anna.remove(&stored.id)), "not_found");
    assert_eq!(refused(ben.download(&stored.id)), "not_found");
    load(&cache, &ben, id).unwrap();

    // A file under the right name that the hub did not sign, or a damaged one, does not count. The hub's takes its place.
    let good = std::fs::read(&kept).unwrap();
    std::fs::write(&kept, &file).unwrap();
    let error = load(&cache, &ben, id).map(|_| ()).unwrap_err();
    assert!(error.contains("does not have it"), "{error}");
    anna.upload(&file).unwrap();
    let again = load(&cache, &ben, id).unwrap();
    let start = Instant::now();
    while std::fs::read(&kept).unwrap() != good {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(again);
}

#[test]
fn past_the_limit_the_avatar_seen_the_longest_ago_goes() {
    let server = start();
    let anna = account(&server, "Anna");
    let ben = Arc::new(account(&server, "Ben"));
    let files = [1, 2, 3, 4].map(|n| built(&[png(64, n)]));
    let limit = files.iter().map(|f| f.len() as u64).max().unwrap() * 5 / 2;
    let stored = files.each_ref().map(|file| anna.upload(file).unwrap());
    let cache = Cache::new("limit");
    // What people put there themselves, one of them by its id.
    let own = ["mine.civpkg".to_owned(), format!("{}.civpkg", stored[3].id)];
    for name in &own {
        std::fs::write(cache.0.join(name), &files[3]).unwrap();
    }
    let load = |i: usize| load_up_to(limit, &cache.0, &ben, id(&stored[i])).unwrap();
    let kept = || [0, 1, 2, 3].map(|i| cache.path(&stored[i].id).exists());

    let shown = load(0);
    cache.wait(&stored[0].id, false);
    drop(load(1));
    cache.wait(&stored[1].id, true);
    // The first is older, but somebody wears it.
    drop(load(2));
    cache.wait(&stored[2].id, true);
    assert_eq!(kept(), [true, false, true, false]);
    // Now it was seen after the third.
    drop(shown);
    cache.wait(&stored[0].id, true);
    drop(load(3));
    cache.wait(&stored[3].id, true);
    assert_eq!(kept(), [true, false, false, true]);
    for name in &own {
        assert_eq!(std::fs::read(cache.0.join(name)).unwrap(), files[3]);
    }
}

#[test]
fn avatars_are_shown_without_room_to_keep_them() {
    let server = start();
    let anna = account(&server, "Anna");
    let ben = Arc::new(account(&server, "Ben"));
    let stored = anna.upload(&built(&[png(64, 1)])).unwrap();
    let cache = Cache::new("no-room");
    // Nothing can be written below a file, as on a full disk.
    let full = cache.0.join("full");
    std::fs::write(&full, b"").unwrap();
    load_up_to(LIMIT, &full, &ben, id(&stored)).unwrap();
    let none = cache.0.join("none");
    std::fs::create_dir(&none).unwrap();
    for limit in [0, 1000] {
        load_up_to(limit, &none, &ben, id(&stored)).unwrap();
    }
    // One thread writes, in order: what would have been written before this is there.
    load(&cache, &ben, id(&stored)).unwrap();
    cache.wait(&stored.id, false);
    assert_eq!(std::fs::read_dir(&none).unwrap().count(), 0);
}

#[test]
fn a_client_adds_a_device_and_deletes_the_account() {
    let server = start();
    let anna = account(&server, "Anna");
    let url = format!("http://{}", server.address);
    let phone = Hub::new(&url, SigningKey::from_bytes(&[5; 32])).unwrap();
    assert_eq!(refused(phone.devices()), "unknown_device");
    let shown = phone.ask_to_be_added("Anna").unwrap();
    assert_eq!((shown.code.len(), shown.expires_in), (9, 900));
    let added = anna.add_device(&shown.code).unwrap();
    let (mine, others): (Vec<_>, Vec<_>) = phone.devices().unwrap().into_iter().partition(|d| d.current);
    assert_eq!((mine.len(), others.len(), &mine[0].id), (1, 1, &added.id));
    assert_eq!(refused(anna.add_device(&shown.code)), "device_code");
    assert_eq!(refused(anna.remove_device("../account")), "not_found");

    phone.remove_device(&others[0].id).unwrap();
    assert_eq!(refused(anna.devices()), "unknown_device", "it tried to sign in again");
    assert_eq!(refused(phone.remove_device(&added.id)), "last_device");
    phone.delete_account().unwrap();
    assert_eq!(refused(phone.delete_account()), "unknown_device");
}

#[test]
fn what_a_lying_hub_sends_is_neither_shown_nor_kept() {
    let server = start();
    let anna = account(&server, "Anna");
    let ben = Arc::new(account(&server, "Ben"));
    let stored = [built(&[png(8, 1)]), built(&[png(8, 2)])].map(|file| anna.upload(&file).unwrap());
    let path = |i: usize| server.data.join("packages").join(format!("{}.civpkg", stored[i].id));
    let (one, other) = (std::fs::read(path(0)).unwrap(), std::fs::read(path(1)).unwrap());
    let id = AvatarId(hex::array(&stored[0].id).unwrap());
    let cache = Cache::new("lies");
    let strangers = built(&[png(8, 1)]);
    let mut damaged = one.clone();
    *damaged.last_mut().unwrap() ^= 1;
    for (bytes, why) in [
        (&other, "another avatar"),
        (&strangers, "signature invalid"),
        (&damaged, "does not match its hash"),
        (&Vec::new(), "truncated"),
    ] {
        std::fs::write(path(0), bytes).unwrap();
        let error = load(&cache, &ben, id).map(|_| ()).unwrap_err();
        assert!(error.contains(why), "{why}: {error}");
        assert_eq!(cache.files(), Vec::<String>::new(), "{why}");
    }
    std::fs::write(path(0), one).unwrap();
    load(&cache, &ben, id).unwrap();
    cache.wait(&stored[0].id, true);
}

#[test]
fn a_client_signs_in_when_it_has_to_and_hears_why_it_may_not() {
    let server = start();
    let anna = account(&server, "Anna");
    assert_eq!(anna.packages().unwrap(), []);
    // The session ends at the hub; the client gets another one by itself.
    let database = rusqlite::Connection::open(server.data.join("hub.db")).unwrap();
    assert_eq!(database.execute("DELETE FROM sessions", []).unwrap(), 1);
    // Or the hub's folder could not be removed.
    drop(database);
    assert_eq!(anna.packages().unwrap(), []);

    let error = anna.upload(b"PK no package at all").unwrap_err();
    assert_eq!(
        error.to_string(),
        "the package did not pass the hub's checks: not a CIVBB package"
    );
    let stranger = Hub::new(&format!("http://{}", server.address), SigningKey::from_bytes(&[9; 32])).unwrap();
    assert_eq!(refused(stranger.packages()), "unknown_device");

    // More than the hub takes is refused before it is sent: 201 MiB would take longer than this, and end in a closed connection.
    let large = vec![0; 201 << 20];
    assert_eq!(refused(anna.upload(&large)), "too_large");
    drop(server);
    assert!(matches!(anna.packages(), Err(Error::Unreachable(_))));
}
