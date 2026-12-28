//! Choosing the avatar (#308, ADR 0240): uploaded ones are listed, chosen, worn without leaving and again after a restart. Skips
//! without a graphics device.

use std::collections::BTreeMap;

use civbb_client::frame::Shows;
use civbb_format::package::{ContentKind, Header, Platform};
use civbb_format::{BlobId, FORMAT_VERSION, SigningKey};
use civbb_protocol::{AvatarId, PlayerId};

use super::*;

/// The hub's program that checks what is uploaded, which `cargo nextest run --workspace` builds.
fn checker() -> PathBuf {
    let test = std::env::current_exe().expect("this program");
    let name = format!("civbb-hub{}", std::env::consts::EXE_SUFFIX);
    let mut found = test.ancestors().map(|folder| folder.join(&name));
    found.find(|path| path.is_file()).expect("build the workspace first")
}

/// The signed package of an avatar called `name`.
fn signed(name: &str) -> Vec<u8> {
    let mut document = civbb_corpus::generate(&civbb_corpus::lean());
    document.name = name.into();
    let package = civbb_format::Package {
        header: Header {
            format_version: FORMAT_VERSION,
            compiler: "test".into(),
            kind: ContentKind::Avatar,
            platform: Platform::Desktop,
            root: BlobId([0; 32]),
            cost: None,
        },
        blobs: BTreeMap::new(),
    };
    package
        .with_document(&document)
        .encode_signed(&SigningKey::from_bytes(&[7; 32]))
}

/// Uploads an avatar called `name` for who keeps the device's key in `folder`.
fn upload(folder: &Path, address: &str, name: &str) -> AvatarId {
    let file = signed(name);
    let key = device_key(&folder.join(files::KEY)).expect("a key");
    let uploaded = Hub::new(address, key).expect("a hub").upload(&file).expect("uploaded");
    AvatarId(civbb_protocol::hex::array(&uploaded.id).expect("an id"))
}

/// The content id of what the player's island shows.
fn worn(runtime: &Runtime) -> Option<AvatarId> {
    let island = runtime.world.get_resource::<client::Player>()?.island?;
    runtime.world.get::<Shows>(island)?.0.content
}

/// The player's id, once joined.
fn joined(runtime: &Runtime) -> Option<PlayerId> {
    match runtime.world.get_resource::<Network>()?.status {
        Status::Joined(id) => Some(id),
        _ => None,
    }
}

/// What `who` is told that the other wears.
fn told(who: &Player) -> Option<AvatarId> {
    who.network.as_ref()?.players.values().next()?.avatar
}

/// Standing on the floor, the height is never twice quite the same.
fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
}

fn press(start: &mut Start, label: &str) {
    let act = find(start, label);
    start.act(act);
}

fn start(runtime: &mut Runtime) -> &mut Start {
    &mut runtime.world.resource_mut::<Screen>().into_inner().start
}

/// Runs the viewer of who keeps their files in `folder` until `watch` returns `false`. `false` without a device.
fn view(folder: &Path, mut watch: impl FnMut(&mut Runtime) -> bool) -> bool {
    let screen = Screen::new(folder, place).expect("a start screen");
    let since = Instant::now();
    let ran = view::start::run_watched(screen, [64, 64], |runtime: &mut Runtime| {
        std::thread::sleep(Duration::from_millis(5));
        assert!(since.elapsed() < WAIT, "not in time:\n{}", read(start(runtime)));
        watch(runtime)
    });
    match ran {
        Ok((summary, _)) => {
            assert_eq!(summary.validation_errors, 0);
            true
        }
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
            eprintln!("skipped: {e}");
            false
        }
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn an_avatar_chosen_is_worn_without_leaving_and_after_a_restart() {
    let (hub, _homes) = start_with("start-avatars", &[4], |c| {
        c.host.clear();
        c.checker = checker();
    });
    let address = format!("http://{}", hub.address);
    let folders = ["avatar-anna", "avatar-ben"].map(Folder::new);
    let [mut anna, mut ben] = folders.each_ref().map(|f| Player::new(&f.0));
    anna.register(&address, "Anna", &hub.invite());
    drop(anna);
    let fox = upload(&folders[0].0, &address, "Fox");
    let owl = upload(&folders[0].0, &address, "Owl");
    ben.register(&address, "Ben", &hub.invite());
    for who in ["who is invited", "friends", "friends and their friends"] {
        ben.press(&format!("Let in {who}"));
    }
    ben.press("Open an instance");
    ben.wait_inside(0);

    let (mut stage, mut still, mut at, mut me) = (0, 0, [0.0; 3], PlayerId(0));
    let ran = view(&folders[0].0, |runtime| {
        ben.step();
        let (now, id, islands) = (worn(runtime), joined(runtime), runtime.len());
        let pos = (runtime.world.get_resource::<client::Player>()).map_or([0.0; 3], |p| p.pos);
        let screen = start(runtime);
        match stage {
            0 if screen.page() == Page::Home && !screen.busy() => {
                press(screen, "Avatars");
                stage = 1;
            }
            1 if screen.page() == Page::Avatars && !screen.busy() => {
                press(screen, "Fox");
                press(screen, "Back");
                press(screen, "Ben's instance");
                stage = 2;
            }
            2 if now == Some(fox) && told(&ben) == Some(fox) && !screen.shows() => {
                // Until the player has landed.
                still = if near(pos, at) { still + 1 } else { 0 };
                at = pos;
                if let Some(id) = id.filter(|_| still > 20) {
                    me = id;
                    assert_eq!(islands, 2, "the world and the player");
                    screen.open(true);
                    press(screen, "Avatars");
                    stage = 3;
                }
            }
            3 if !screen.busy() => {
                press(screen, "Owl");
                stage = 4;
            }
            4 if now == Some(owl) && told(&ben) == Some(owl) => {
                assert_eq!((islands, id), (2, Some(me)));
                assert!(near(pos, at), "moved from {at:?} to {pos:?}");
                stage = 5;
                return false;
            }
            _ => {}
        }
        true
    });
    if !ran {
        return;
    }
    assert_eq!(stage, 5);

    // The next start.
    ben.wait_inside(0);
    let mut entered = false;
    view(&folders[0].0, |runtime| {
        ben.step();
        let now = worn(runtime);
        let screen = start(runtime);
        if screen.page() == Page::Home && !screen.busy() {
            press(screen, "Ben's instance");
        }
        entered = now == Some(owl) && told(&ben) == Some(owl);
        !entered
    });
    assert!(entered);
}

#[test]
fn a_file_dropped_on_the_start_screen_is_at_the_hub_until_it_is_removed() {
    let (hub, _homes) = start_with("start-upload", &[4], |c| {
        c.host.clear();
        c.checker = checker();
    });
    let address = format!("http://{}", hub.address);
    let folder = Folder::new("upload-anna");
    let mut anna = Player::new(&folder.0);
    anna.register(&address, "Anna", &hub.invite());
    let file = folder.0.join("fox.civpkg");
    std::fs::write(&file, signed("Fox")).expect("written");

    anna.press("Avatars");

    anna.start.upload(file);
    assert!(!anna.start.busy(), "nothing waits for an upload");
    anna.wait("uploaded", |p| read(&p.start).contains("Fox is at the hub."));
    anna.settle();
    anna.press("Fox");
    let fox = anna.start.chosen().expect("chosen");
    anna.press("The plain avatar");
    assert_eq!(anna.start.chosen(), None);
    anna.press("Remove one");
    anna.press("Fox");
    anna.press("Yes, remove Fox");
    anna.says("You have no avatars at this hub yet.");

    let key = device_key(&folder.0.join(files::KEY)).expect("a key");
    let left = Hub::new(&address, key).expect("a hub").packages().expect("a list");
    assert!(left.is_empty(), "{fox:?} is still there");
}

#[test]
fn an_avatar_that_the_hub_lacks_leaves_the_plain_one_and_a_sentence() {
    let (hub, _homes) = hub("start-no-avatar");
    let folder = Folder::new("no-avatar");
    let mut anna = Player::new(&folder.0);
    anna.register(&format!("http://{}", hub.address), "Anna", &hub.invite());
    anna.press("Open an instance");
    drop(anna);
    let file = format!(r#"{{ "version": 1, "avatar": "{}" }}"#, "ee".repeat(32));
    std::fs::write(folder.0.join("settings.json"), file).expect("written");

    let mut seen = false;
    let ran = view(&folder.0, |runtime| {
        let (now, id) = (worn(runtime), joined(runtime));
        let screen = start(runtime);
        if screen.page() == Page::Home && !screen.busy() {
            press(screen, "Your instance");
        }
        if now.is_some() && id.is_some() {
            assert_ne!(now, Some(AvatarId([0xee; 32])));
            screen.open(true);
            seen = read(screen).contains("Your avatar can't be worn: ");
            return !seen;
        }
        true
    });
    assert!(!ran || seen);
}
