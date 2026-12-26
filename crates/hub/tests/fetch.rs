//! The hub's own client and the game's loader against a hub (#275, ADR 0210): one account uploads, another one's client finds the
//! avatar by its id, checks it and keeps it.

use std::path::PathBuf;
use std::sync::Arc;

use bevy_tasks::block_on;
use civbb_client::net::fetch::loader;
use civbb_client::package::Handle;
use civbb_format::{Package, SigningKey};
use civbb_hub_client::{Error, Hub};
use civbb_protocol::{AvatarId, hex};

use crate::client::{Device, Server};
use crate::packages::{built, png};

/// A hub that believes in its address, as real clients sign it.
fn start() -> Server {
    Server::start(|c| c.host.clear())
}

/// The client of a new account called `name`.
fn account(hub: &Server, name: &str) -> Hub {
    let device = Device::new(name);
    let host = hub.address.to_string();
    let (status, body) = hub.send(device.register_at(&host, &hub.invite(), &hub.challenge()));
    assert_eq!(status, 201, "{body}");
    Hub::new(&format!("http://{host}"), device.key()).unwrap()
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
}

impl Drop for Cache {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn refused<T: std::fmt::Debug>(answer: Result<T, Error>) -> String {
    match answer {
        Err(Error::Refused { code, .. }) => code,
        other => panic!("{other:?}"),
    }
}

/// The avatar `id` as a client with this cache gets it.
fn load(cache: &Cache, hub: &Arc<Hub>, id: AvatarId) -> Result<Handle, String> {
    let load = loader(cache.0.clone(), Vec::new(), hub.clone());
    block_on(load(id).expect("it always tries"))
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
    let name = format!("{}.civpkg", stored.id);
    assert_eq!(cache.files(), std::slice::from_ref(&name));

    // From now on it is here, also when nobody has it at the hub any more.
    anna.remove(&stored.id).unwrap();
    assert_eq!(refused(anna.remove(&stored.id)), "not_found");
    assert_eq!(refused(ben.download(&stored.id)), "not_found");
    load(&cache, &ben, id).unwrap();

    // A file under the right name that the hub did not sign, or a damaged one, does not count. The hub's takes its place.
    let kept = cache.0.join(name);
    let good = std::fs::read(&kept).unwrap();
    std::fs::write(&kept, &file).unwrap();
    let error = load(&cache, &ben, id).map(|_| ()).unwrap_err();
    assert!(error.contains("does not have it"), "{error}");
    anna.upload(&file).unwrap();
    load(&cache, &ben, id).unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), good);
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
}

#[test]
fn a_client_signs_in_when_it_has_to_and_hears_why_it_may_not() {
    let server = start();
    let anna = account(&server, "Anna");
    assert_eq!(anna.packages().unwrap(), []);
    // The session ends at the hub; the client gets another one by itself.
    let database = rusqlite::Connection::open(server.data.join("hub.db")).unwrap();
    assert_eq!(database.execute("DELETE FROM sessions", []).unwrap(), 1);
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
