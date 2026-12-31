//! Settings and saved avatar parameters are there again at the next start (#306, ADR 0230): what the player changes, not what
//! flags say; a file that is damaged, newer or full of nonsense gives defaults; two clients with one folder keep each other's
//! changes. No test reads or writes the settings of whoever runs it: each has a folder of its own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use civbb_anim::ik::Targets;
use civbb_audio::capture::frames;
use civbb_audio::device::Device;
use civbb_audio::mixer::mixer;
use civbb_audio::process::Parts;
use civbb_client::comfort::Comfort;
use civbb_client::frame::Runtime;
use civbb_client::gamepad::{SMOOTH, SNAP, Turning};
use civbb_client::hearing::{Devices, Hearing};
use civbb_client::menu::ExpressionMenu;
use civbb_client::nameplates::Nameplates;
use civbb_client::net::{Connect, Link};
use civbb_client::package::{Handle, Package};
use civbb_client::player::{Input, Player};
use civbb_client::safety::{Safety, Who};
use civbb_client::settings::{Flags, Hands, Kept, Pick, Settings, Tracker, Turn};
use civbb_client::sounds::AvatarSounds;
use civbb_client::toys::Toys;
use civbb_client::tracking::Scripted;
use civbb_client::voice::{Talk, Voice};
use civbb_client::vr::{HeadsetPoses, Steer, Vr};
use civbb_core::math::Pose;
use civbb_format::state::{Entry, EntryKind, Range};
use civbb_protocol::thing::{Adjust, Item, Part, Spot};
use civbb_protocol::{AvatarId, InstanceId};
use civbb_ui::radial::{Pointer, Ring};
use civbb_xr::{Poses, xr};
use serde_json::{Value, json};

const DT: f32 = 1.0 / 60.0;

/// A folder of its own, gone with it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("civbb-settings-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed));
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        Folder(folder)
    }

    fn open(&self) -> Kept {
        Kept::open(self.0.clone())
    }

    fn file(&self) -> PathBuf {
        self.0.join("settings.json")
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.file()).expect("a file")).expect("whole")
    }

    fn put(&self, bytes: &[u8]) {
        std::fs::create_dir_all(&self.0).expect("a folder");
        std::fs::write(self.file(), bytes).expect("written");
    }

    /// The files there are.
    fn names(&self) -> Vec<String> {
        let files = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut names: Vec<String> = files.map(|f| f.file_name().into_string().expect("a name")).collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn param(name: &str, kind: EntryKind, range: Option<Range>, saved: bool) -> Entry {
    Entry {
        range,
        saved,
        external: true,
        ..Entry::new(name, kind, 0.0)
    }
}

const FLOAT: Range = Range::Float {
    min: 0.0,
    max: 1.0,
    bits: 8,
};

/// The build `id` of an avatar called `name` with `params` after its own.
fn avatar(name: &str, id: u8, params: Vec<Entry>) -> Handle {
    let mut doc = civbb_corpus::generate(&civbb_corpus::lean());
    doc.name = name.into();
    doc.state.entries.extend(params);
    Package::named(doc, Vec::new(), Some(AvatarId([id; 32])))
}

fn hat_and_hue(name: &str, id: u8) -> Handle {
    let params = vec![
        param("Hat", EntryKind::Bool, None, true),
        param("Hue", EntryKind::Float, Some(FLOAT), true),
        param("Wave", EntryKind::Bool, None, false),
    ];
    avatar(name, id, params)
}

/// A client without a window that keeps its settings in `kept`, the player wearing `package`.
fn client(kept: Kept, package: &Handle) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_kept(kept);
    wear(&mut runtime, package);
    runtime.step(DT);
    runtime
}

fn wear(runtime: &mut Runtime, package: &Handle) {
    let e = runtime.spawn_package(package, 0, true, Pose::IDENTITY);
    runtime.world.resource_mut::<Player>().island = Some(e);
}

fn entry(package: &Handle, name: &str) -> u32 {
    package.avatar.state.find(name).expect("an entry")
}

/// The value of `name` on the `k`th avatar, showing `package`.
fn value(runtime: &Runtime, k: usize, package: &Handle, name: &str) -> f32 {
    runtime.islands()[k].params()[entry(package, name) as usize]
}

fn device(name: &str) -> Device {
    let host = if cfg!(windows) { "wasapi" } else { "alsa" };
    Device {
        id: format!("{host}:{name}").parse().expect("an id"),
        name: name.into(),
    }
}

/// Everything there is to set, as `view` puts it together from `flags` and what `folder` keeps.
fn everything(folder: &Folder, flags: Flags, package: &Handle) -> Runtime {
    let mut kept = folder.open();
    let set = flags.over(Some(&mut kept), true);
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.world.resource_mut::<Comfort>().vignette = set.vignette.unwrap_or(1.0);
    let (control, _) = mixer();
    runtime.world.insert_resource(Hearing::new(control.clone()));
    runtime.world.insert_resource(Devices::listed(None, Default::default));
    runtime.add_sounds(AvatarSounds::new(control.clone(), set.sounds.unwrap_or(1.0)).0);
    // Nobody answers there; the microphone is the test's.
    let mut link = Link::connect(Connect {
        addr: "127.0.0.1:9".parse().expect("an address"),
        certificate: Vec::new(),
        place: InstanceId(1).into(),
    })
    .expect("a thread");
    let (_, frames) = frames();
    let voice = Voice::start(
        link.voice().expect("a line"),
        control,
        Some(frames),
        set.talk.unwrap_or_default(),
    );
    let mut voice = voice.expect("a thread");
    voice.process(Parts::default());
    runtime.add_network(link);
    runtime.add_voice(voice);
    runtime.add_kept(kept);
    // A muted microphone is so before the first frame.
    assert_eq!(
        runtime.world.resource::<Voice>().open(),
        set.talk == Some(Talk::Open) && !runtime.world.resource::<Voice>().muted()
    );
    let mut vr = Vr::new(set.turning.unwrap_or_default(), set.steer.unwrap_or_default());
    vr.seated = set.seated.unwrap_or(false);
    vr.one_handed = set.one_handed.flatten();
    runtime.add_headset(vr);
    wear(&mut runtime, package);
    runtime.step(DT);
    runtime
}

#[test]
fn what_the_player_set_is_there_at_the_next_start() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let mut runtime = everything(&folder, Flags::default(), &package);
    let world = &mut runtime.world;
    assert_eq!(world.resource::<Hearing>().volume(), 1.0);
    world.resource_mut::<Hearing>().set_volume(0.3);
    world.resource_mut::<AvatarSounds>().volume = 0.6;
    world.resource_mut::<Devices>().choose(Some(device("speakers")));
    world.resource_mut::<Comfort>().vignette = 0.25;
    world.resource_mut::<Player>().eye_height = Some(1.9);
    {
        let mut voice = world.resource_mut::<Voice>();
        voice.set_talk(Talk::Open);
        voice.choose(Some(device("microphone")));
        voice.process(Parts {
            noise: false,
            ..Parts::default()
        });
        voice.mute(true);
    }
    {
        let mut vr = world.resource_mut::<Vr>();
        (vr.height, vr.seated, vr.one_handed) = (Some(1.72), true, Some(1));
        (vr.steer, vr.pad.turning) = (Steer::Hand, Turning::Snap(SNAP));
    }
    let (hat, hue, wave) = (entry(&package, "Hat"), entry(&package, "Hue"), entry(&package, "Wave"));
    let mut island = runtime.island_mut(0);
    island.set_param(hat, 1.0);
    island.set_param(hue, 0.3);
    island.set_param(wave, 1.0);
    // The last frame before the window closes.
    runtime.step(DT);
    drop(runtime);
    assert_eq!(folder.names(), ["settings.json", "settings.lock"]);

    let runtime = everything(&folder, Flags::default(), &package);
    let world = &runtime.world;
    assert_eq!(world.resource::<Hearing>().volume(), 0.3);
    assert_eq!(world.resource::<AvatarSounds>().volume, 0.6);
    assert_eq!(world.resource::<Devices>().chosen(), Some(&device("speakers")));
    assert_eq!(world.resource::<Comfort>().vignette, 0.25);
    assert_eq!(world.resource::<Player>().eye_height, Some(1.9));
    let voice = world.resource::<Voice>();
    assert_eq!((voice.talk(), voice.muted(), voice.open()), (Talk::Open, true, false));
    assert_eq!(voice.device(), Some(&device("microphone")));
    assert_eq!(
        voice.parts(),
        Parts {
            noise: false,
            ..Parts::default()
        }
    );
    let vr = world.resource::<Vr>();
    assert_eq!((vr.height, vr.seated, vr.one_handed), (Some(1.72), true, Some(1)));
    assert_eq!((vr.steer, vr.pad.turning), (Steer::Hand, Turning::Snap(SNAP)));
    let values = ["Hat", "Hue", "Wave"].map(|name| value(&runtime, 0, &package, name));
    assert_eq!(values, [1.0, 0.3, 0.0], "only what is marked saved");
    let shared = package.avatar.state.entries.iter().filter(|e| e.saved).count();
    let kept = runtime.world.resource::<Kept>().settings();
    let own = kept.avatars.values().next().expect("the avatar");
    assert!(own.parameters.len() < shared.max(3), "only what was changed: {own:?}");
}

#[test]
fn who_may_touch_is_kept_and_the_rest_of_safety_is_not() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let who = civbb_protocol::Identity([3; 16]);
    let start = || {
        let mut runtime = client(folder.open(), &package);
        runtime.world.insert_resource(Safety::default());
        runtime.step(DT);
        runtime
    };
    let mut runtime = start();
    let mut safety = runtime.world.resource_mut::<Safety>();
    (safety.contacts, safety.friends_only) = (Who::Nobody, true);
    safety.hide(who, true);
    runtime.step(DT);
    drop(runtime);
    let runtime = start();
    let safety = runtime.world.resource::<Safety>();
    assert_eq!(safety.contacts, Who::Nobody);
    assert!(!safety.friends_only && !safety.hides(who));
}

#[test]
fn the_personal_space_is_kept() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let start = || {
        let mut runtime = client(folder.open(), &package);
        runtime.world.insert_resource(Safety::default());
        runtime.step(DT);
        runtime
    };
    let mut runtime = start();
    let mut safety = runtime.world.resource_mut::<Safety>();
    (safety.space, safety.friends_too) = (1.5, true);
    runtime.step(DT);
    drop(runtime);
    let runtime = start();
    let safety = runtime.world.resource::<Safety>();
    assert_eq!((safety.space, safety.friends_too), (1.5, true));
    drop(runtime);
    // Outside what the dial goes to: nobody set that.
    for bad in ["2.5", "-1.0"] {
        folder.put(format!(r#"{{"version": 1, "space": {bad}}}"#).as_bytes());
        assert_eq!(start().world.resource::<Safety>().space, 0.0, "{bad}");
    }
}

#[test]
fn how_strong_items_change_the_view_is_kept() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let start = || {
        let mut runtime = client(folder.open(), &package);
        runtime.world.insert_resource(Toys::default());
        runtime.step(DT);
        runtime
    };
    let strength = |r: &Runtime| r.world.resource::<Toys>().effect_strength();
    let mut runtime = start();
    assert_eq!(strength(&runtime), 0.5, "nobody set it");
    runtime.world.resource_mut::<Toys>().set_effect_strength(0.0);
    runtime.step(DT);
    drop(runtime);
    assert_eq!(strength(&start()), 0.0);
    for bad in ["1.5", "-1.0"] {
        folder.put(format!(r#"{{"version": 1, "effects": {bad}}}"#).as_bytes());
        assert_eq!(strength(&start()), 0.5, "{bad}");
    }
}

#[test]
fn names_switched_off_stay_off() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let start = || {
        let mut runtime = client(folder.open(), &package);
        runtime.world.insert_resource(Nameplates::default());
        runtime.step(DT);
        runtime
    };
    let mut runtime = start();
    assert!(runtime.world.resource::<Nameplates>().on);
    runtime.world.resource_mut::<Nameplates>().on = false;
    runtime.step(DT);
    drop(runtime);
    assert!(!start().world.resource::<Nameplates>().on);
}

#[test]
fn a_flag_wins_and_is_not_kept_also_when_something_else_is() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    folder.put(
        json!({
            "version": 1, "avatar_sounds": 0.5, "talk": "open", "muted": true, "vignette": 0.1,
            "headset": { "vignette": 0.4, "turning": "smooth", "steering": "head", "hands": "right" },
        })
        .to_string()
        .as_bytes(),
    );
    let before = folder.json();
    let flags = Flags {
        turning: Some(Turning::Snap(SNAP)),
        steer: Some(Steer::Hand),
        vignette: Some(0.9),
        seated: Some(true),
        one_handed: Some(Some(0)),
        talk: Some(Talk::Push),
        sounds: Some(0.0),
    };
    let mut runtime = everything(&folder, flags, &package);
    let world = &runtime.world;
    let vr = *world.resource::<Vr>();
    assert_eq!(
        (vr.pad.turning, vr.steer, vr.seated, vr.one_handed),
        (Turning::Snap(SNAP), Steer::Hand, true, Some(0))
    );
    assert_eq!(world.resource::<Comfort>().vignette, 0.9);
    assert_eq!(world.resource::<AvatarSounds>().volume, 0.0);
    let voice = world.resource::<Voice>();
    assert_eq!((voice.talk(), voice.muted()), (Talk::Push, false));
    runtime.step(DT);
    runtime.world.resource_mut::<Hearing>().set_volume(0.7);
    // What the player changes is kept, though a flag said something about it.
    runtime.world.resource_mut::<Vr>().pad.turning = Turning::Smooth(SMOOTH);
    runtime.world.resource_mut::<Vr>().one_handed = None;
    runtime.step(DT);
    drop(runtime);
    let mut wanted = before;
    wanted["volume"] = json!(f64::from(0.7f32));
    wanted["headset"]["hands"] = json!("both");
    assert_eq!(folder.json(), wanted);

    // The desktop has a vignette of its own, and the gamepad does not turn as the headset does.
    let mut kept = folder.open();
    let set = Flags::default().over(Some(&mut kept), false);
    assert_eq!((set.vignette, set.turning, set.seated), (Some(0.1), None, None));
    drop(kept);
    let mut file = folder.json();
    file["turning"] = json!("snap");
    folder.put(file.to_string().as_bytes());
    let set = Flags::default().over(Some(&mut folder.open()), false);
    assert_eq!(set.turning, Some(Turning::Snap(SNAP)));
    assert_eq!(Flags::default().over(None, false), Flags::default());
}

/// Neither starting nor walking around writes anything.
#[test]
fn nothing_is_written_unless_something_is_set() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let mut runtime = everything(&folder, Flags::default(), &package);
    for _ in 0..30 {
        runtime.world.resource_mut::<civbb_client::player::Input>().forward = 1.0;
        runtime.step(DT);
    }
    drop(runtime);
    assert_eq!(folder.names(), [""; 0]);
}

#[test]
fn a_damaged_or_newer_file_is_put_aside_and_the_defaults_hold() {
    let whole = json!({ "version": 1, "volume": 0.5 }).to_string();
    for (bytes, aside) in [
        (&b""[..], "settings.damaged.json"),
        (&whole.as_bytes()[..whole.len() - 3], "settings.damaged.json"),
        (&[0xff; 100], "settings.damaged.json"),
        (b"[]", "settings.damaged.json"),
        (b"{}", "settings.damaged.json"),
        (br#"{"version":1,"volume":"loud"}"#, "settings.damaged.json"),
        (&"[".repeat(100_000).into_bytes(), "settings.damaged.json"),
        (br#"{"version":2,"volume":{"left":1}}"#, "settings.newer.json"),
    ] {
        let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
        folder.put(bytes);
        let mut runtime = client(folder.open(), &package);
        assert_eq!(runtime.world.resource::<Kept>().settings(), &Settings::default());
        assert_eq!(std::fs::read(folder.0.join(aside)).expect("put aside"), bytes);
        // And from here on it is as if there had been none.
        runtime.world.resource_mut::<Player>().eye_height = Some(1.5);
        runtime.step(DT);
        drop(runtime);
        assert_eq!(folder.json(), json!({ "version": 1, "eye_height": 1.5 }));
        assert_eq!(folder.open().settings().eye_height, Some(1.5));
    }
}

/// While a client runs, a newer one starts with the same folder: its file stays as it is.
#[test]
fn a_newer_clients_file_is_not_written_to() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let mut runtime = client(folder.open(), &package);
    let newer = br#"{"version":2}"#;
    folder.put(newer);
    runtime.world.resource_mut::<Player>().eye_height = Some(1.5);
    runtime.step(DT);
    drop(runtime);
    assert_eq!(std::fs::read(folder.file()).expect("there"), newer);
}

#[test]
fn values_nobody_could_have_set_are_not_taken() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let id = "01".repeat(32);
    folder.put(
        json!({
            "version": 1, "volume": 1e39, "avatar_sounds": -1, "vignette": 1.5, "eye_height": 1000, "unknown": [1],
            "speakers": { "device": { "id": "nonsense", "name": "" } },
            "headset": { "height": 0, "vignette": 0.5 },
            "avatars": { &id: { "name": "Mia", "parameters": { "Hat": 0.5, "Hue": 7, "Wave": 1, "Gone": 1, "platform/Grounded": 0 } } },
        })
        .to_string()
        .as_bytes(),
    );
    let runtime = everything(&folder, Flags::default(), &package);
    let world = &runtime.world;
    assert_eq!(world.resource::<Hearing>().volume(), 1.0);
    assert_eq!(world.resource::<AvatarSounds>().volume, 1.0);
    assert_eq!(world.resource::<Devices>().chosen(), None);
    assert_eq!(world.resource::<Player>().eye_height, None);
    assert_eq!(world.resource::<Vr>().height, None);
    assert_eq!(world.resource::<Comfort>().vignette, 0.5, "what is right holds");
    let values = ["Hat", "Hue", "Wave"].map(|name| value(&runtime, 0, &package, name));
    assert_eq!(values, [0.0; 3]);
    drop(runtime);
    // What a later version of this file has stays there.
    assert_eq!(folder.json()["unknown"], json!([1]));
}

#[test]
fn an_avatar_built_again_keeps_what_it_still_has() {
    let folder = Folder::new();
    let first = hat_and_hue("Mia", 1);
    let mut runtime = client(folder.open(), &first);
    for (name, v) in [("Hat", 1.0), ("Hue", 0.75)] {
        let e = entry(&first, name);
        runtime.island_mut(0).set_param(e, v);
    }
    runtime.step(DT);

    // Without a restart: the next build with one parameter gone, one of another range and a new one, and others.
    let changed = vec![
        param("Tail", EntryKind::Bool, None, true),
        param("Hue", EntryKind::Float, Some(FLOAT), true),
        param("Hat", EntryKind::Bool, None, false),
    ];
    let second = avatar("Mia", 2, changed);
    let other = hat_and_hue("Ben", 3);
    for package in [&second, &other, &first] {
        wear(&mut runtime, package);
        runtime.step(DT);
    }
    let all = |runtime: &Runtime| {
        assert_eq!(value(runtime, 1, &second, "Hue"), 0.75);
        assert_eq!(value(runtime, 1, &second, "Hat"), 0.0, "no longer saved");
        assert_eq!(value(runtime, 1, &second, "Tail"), 0.0);
        assert_eq!(value(runtime, 2, &other, "Hue"), 0.0, "another avatar");
        assert_eq!(value(runtime, 3, &first, "Hat"), 1.0);
        assert_eq!(value(runtime, 3, &first, "Hue"), 0.75);
    };
    all(&runtime);
    drop(runtime);

    let mut runtime = client(folder.open(), &first);
    for package in [&second, &other, &first] {
        wear(&mut runtime, package);
        runtime.step(DT);
    }
    all(&runtime);
    // The builds go their own ways from here.
    wear(&mut runtime, &second);
    runtime.step(DT);
    runtime.island_mut(4).set_param(entry(&second, "Hue"), 0.5);
    runtime.step(DT);
    drop(runtime);
    let hue = |package: &Handle| value(&client(folder.open(), package), 0, package, "Hue");
    assert_eq!((hue(&first), hue(&second)), (0.75, 0.5));
    assert_eq!(folder.json()["avatars"].as_object().expect("avatars").len(), 2);
}

/// Clients with one folder, started again and again, each changing something else every time: every write is whole, and none
/// undoes another's.
#[test]
fn clients_with_one_folder_keep_each_others_changes() {
    const CLIENTS: usize = 4;
    const STARTS: usize = 8;
    let folder = Folder::new();
    let names: Vec<String> = (0..CLIENTS * STARTS).map(|i| format!("Part {i}")).collect();
    let params = names.iter().map(|name| param(name, EntryKind::Bool, None, true));
    let package = avatar("Mia", 1, params.collect());
    std::thread::scope(|s| {
        for mine in names.chunks(STARTS) {
            let (folder, package) = (&folder, &package);
            s.spawn(move || {
                for name in mine {
                    let mut runtime = client(folder.open(), package);
                    runtime.island_mut(0).set_param(entry(package, name), 1.0);
                    runtime.step(DT);
                }
            });
        }
    });
    let runtime = client(folder.open(), &package);
    let lost: Vec<&String> = (names.iter().filter(|n| value(&runtime, 0, &package, n) != 1.0)).collect();
    assert!(lost.is_empty(), "{lost:?}");
    drop(runtime);
    assert_eq!(folder.names(), ["settings.json", "settings.lock"], "nothing left over");
}

/// A dial being turned is written once it rests, not at every step; without closing the client.
#[test]
fn changes_are_gathered_and_then_written_while_the_client_runs() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let mut runtime = client(folder.open(), &package);
    let start = Instant::now();
    for i in 1..=100 {
        runtime.world.resource_mut::<Comfort>().vignette = i as f32 / 100.0;
        runtime.step(DT);
        assert!(!folder.file().exists() || start.elapsed() > Duration::from_millis(900));
    }
    while !folder.file().exists() {
        assert!(start.elapsed() < Duration::from_secs(20), "never written");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(folder.json()["vignette"], 1.0);
}

/// The folder can't be made, as a file has its name: the client runs all the same, and ends.
#[test]
fn a_client_that_can_keep_nothing_runs() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    std::fs::write(&folder.0, b"in the way").expect("a file");
    let mut runtime = client(folder.open(), &package);
    runtime.world.resource_mut::<Player>().eye_height = Some(1.5);
    runtime.step(DT);
    drop(runtime);
    assert!(Path::new(&folder.0).is_file());
    std::fs::remove_file(&folder.0).expect("removed");
}

/// A client without a node that keeps its settings in `folder`, with one item for `part` in the box, one of it made and in
/// the player's right hand.
fn holding(folder: &Folder, part: civbb_format::item::Part) -> Runtime {
    let mut item = civbb_corpus::items::unknown();
    if let civbb_format::Role::Item(item) = &mut item.role {
        item.wear = Some(civbb_format::item::Wear {
            part,
            position: [0.0; 3],
            rotation: Pose::IDENTITY.rot,
            width: 0.1,
        });
    }
    let item = Package::named(item, Vec::new(), Some(AvatarId([1; 32])));
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_menu();
    runtime.add_toys(None);
    runtime.items_mut().expect("added").add(&item);
    runtime.world.insert_resource(Toys::offering(vec![Item {
        package: [1; 32],
        name: "Item".into(),
    }]));
    runtime.add_kept(folder.open());
    wear(&mut runtime, &hat_and_hue("Mia", 2));
    runtime.world.resource_mut::<Toys>().make(0);
    run(&mut runtime, 3);
    runtime.world.resource_mut::<Input>().take[1] = true;
    run(&mut runtime, 30);
    runtime
}

fn run(runtime: &mut Runtime, n: usize) {
    (0..n).for_each(|_| _ = runtime.step(DT));
}

/// Puts on what the hand holds; how it then sits, and where.
fn put_on(runtime: &mut Runtime) -> (Part, Adjust) {
    runtime.world.resource_mut::<Toys>().put_on();
    run(runtime, 30);
    let things = runtime.world.resource::<Toys>().things(None).expect("without a node");
    match things.all.values().next().expect("one").spot {
        Spot::Worn { part, adjust, .. } => (part, adjust),
        spot => panic!("not worn: {spot:?}"),
    }
}

fn dial(runtime: &mut Runtime, part: Part, k: usize, value: f32) {
    runtime.world.resource_mut::<Toys>().dial(None, part, k, value);
    run(runtime, 30);
}

#[test]
fn a_worn_thing_sits_as_it_was_dialled() {
    use civbb_format::item::Part::Head;
    let folder = Folder::new();
    let mut runtime = holding(&folder, Head);
    assert_eq!(put_on(&mut runtime), (Part::Head, Adjust::default()));
    dial(&mut runtime, Part::Head, 1, 0.8);
    dial(&mut runtime, Part::Head, 6, 0.2);
    let mine = Adjust {
        shift: [0, 76, 0],
        size: -77,
        ..Adjust::default()
    };
    // Taken off the usual way: the menu's wish.
    runtime.world.resource_mut::<Toys>().take_off(Part::Head);
    run(&mut runtime, 30);
    runtime.world.resource_mut::<Input>().take[1] = true;
    run(&mut runtime, 30);
    assert_eq!(put_on(&mut runtime), (Part::Head, mine), "put on again");
    drop(runtime);
    let kept = &folder.json()["items"][&"01".repeat(32)]["parts"];
    assert_eq!(*kept, json!({ "head": [0, 76, 0, 0, 0, 0, -77] }));
    let mut runtime = holding(&folder, Head);
    assert_eq!(put_on(&mut runtime), (Part::Head, mine), "after a restart");
}

#[test]
fn each_hand_has_its_own_and_a_silly_number_is_none() {
    use civbb_format::item::Part::Hand;
    let folder = Folder::new();
    let right = json!([300, 0, 0, 0, 0, 0, 0]);
    let key = "01".repeat(32);
    let parts = json!({ "left_hand": [5, 0, 0, 0, 0, 0, 0], "right_hand": right, "head": [-200, 0, 0, 0, 0, 0, 0] });
    folder.put(
        json!({ "version": 1, "volume": 0.5, "items": { key.as_str(): { "used": 1, "parts": parts } } })
            .to_string()
            .as_bytes(),
    );
    let mut runtime = holding(&folder, Hand);
    assert_eq!(runtime.world.resource::<Kept>().settings().volume, Some(0.5));
    // The right hand puts it on the left.
    let five = Adjust {
        shift: [5, 0, 0],
        ..Adjust::default()
    };
    assert_eq!(put_on(&mut runtime), (Part::LeftHand, five));
    drop(runtime);
    assert_eq!(folder.json()["items"][&key]["parts"]["right_hand"], right);
}

/// A client on `folder` with the trackers that `add` adds, as `view` does before the avatar is there.
fn with_trackers(folder: &Folder, package: &Handle, add: impl FnOnce(&mut Runtime)) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.add_player();
    add(&mut runtime);
    runtime.add_kept(folder.open());
    wear(&mut runtime, package);
    runtime.step(DT);
    runtime
}

/// A headset client on `folder`, the player wearing `package`.
fn tracked(folder: &Folder, package: &Handle) -> Runtime {
    with_trackers(folder, package, |runtime| runtime.add_headset(Vr::default()))
}

/// Steps with the headset at head height and body trackers where `trackers` says (hips, chest, left foot, right foot); the
/// targets the player's island then has.
fn tracks(runtime: &mut Runtime, trackers: &[usize], calibrate: bool) -> Targets {
    let at = |x: f32, y: f32| xr::Posef {
        orientation: xr::Quaternionf {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        position: xr::Vector3f { x, y, z: 0.0 },
    };
    let mut poses = Poses {
        head: Some(at(0.0, 1.6)),
        calibrate,
        ..Poses::default()
    };
    for &i in trackers {
        poses.trackers[i] = Some(at(0.1 * i as f32, 1.0 - 0.3 * i as f32));
    }
    runtime.world.insert_resource(HeadsetPoses(poses));
    run(runtime, 2);
    runtime.islands()[0].targets
}

#[test]
fn a_calibration_is_there_at_the_next_start_for_that_build_only() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let mut runtime = tracked(&folder, &package);
    tracks(&mut runtime, &[0, 2], false);
    let calibrated = {
        tracks(&mut runtime, &[0, 2], true);
        tracks(&mut runtime, &[0, 2], false)
    };
    assert!(calibrated.hips.is_some() && calibrated.feet[0].is_some());
    drop(runtime);
    let kept = &folder.json()["avatars"][&"01".repeat(32)]["trackers"];
    assert_eq!(
        (&kept[0]["role"], &kept[1]["role"]),
        (&json!("hips"), &json!("left_foot"))
    );
    let mut runtime = tracked(&folder, &package);
    assert_eq!(tracks(&mut runtime, &[0, 2], false), calibrated, "without calibrating");
    drop(runtime);

    // Built again, the avatar may have other bones.
    let again = hat_and_hue("Mia", 2);
    let mut runtime = tracked(&folder, &again);
    let targets = tracks(&mut runtime, &[0, 2], false);
    assert_eq!((targets.hips, targets.feet), (None, [None; 2]));
    drop(runtime);

    // With one tracker fewer.
    let mut runtime = tracked(&folder, &package);
    tracks(&mut runtime, &[0], true);
    drop(runtime);
    let mut runtime = tracked(&folder, &package);
    let targets = tracks(&mut runtime, &[0, 2], false);
    assert!(targets.hips.is_some() && targets.feet[0].is_none());
}

#[test]
fn scripted_trackers_are_not_kept() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let hips = json!([{ "role": "hips", "pos": [0.0, 9.0, 0.0], "rot": [0.0, 0.0, 0.0, 1.0] }]);
    let avatar = json!({ "name": "Mia", "used": 1, "trackers": hips });
    folder.put(
        json!({ "version": 1, "avatars": { "01".repeat(32): avatar } })
            .to_string()
            .as_bytes(),
    );
    let mut runtime = with_trackers(&folder, &package, |runtime| runtime.add_trackers(Scripted::new(6)));
    run(&mut runtime, 3);
    let hips_now = runtime.islands()[0].targets.hips.expect("scripted");
    assert!(hips_now.pos[1] < 5.0, "what was kept is not given: {hips_now:?}");
    drop(runtime);
    assert_eq!(folder.json()["avatars"][&"01".repeat(32)]["trackers"], hips);
}

#[test]
fn a_reset_avatar_and_the_gamepads_turning_are_there_at_the_next_start() {
    let (folder, package) = (Folder::new(), hat_and_hue("Mia", 1));
    let avatar = json!({ "name": "Mia", "used": 1, "parameters": { "Hat": 1.0, "Hue": 0.4 } });
    folder.put(
        json!({ "version": 1, "eye_height": 0.2, "avatars": { "01".repeat(32): avatar } })
            .to_string()
            .as_bytes(),
    );
    let size = |runtime: &Runtime| {
        let player = runtime.world.resource::<Player>();
        (player.eye_height, player.scale)
    };
    let mut runtime = client(folder.open(), &package);
    assert_eq!(value(&runtime, 0, &package, "Hat"), 1.0);
    assert_eq!(size(&runtime).0, Some(0.2));
    let menu = &package.avatar.avatar().expect("an avatar").expressions.as_ref();
    let pages = menu.expect("a menu").menu.controls.len() + 1;
    let screen = [1280.0, 720.0];
    runtime.world.resource_mut::<ExpressionMenu>().screen = screen;
    let press = |runtime: &mut Runtime, n, i| {
        let ring = Ring::new(screen);
        runtime.world.resource_mut::<ExpressionMenu>().pointer = Pointer {
            pos: ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(n, i)),
            press: true,
            ..Pointer::default()
        };
        runtime.step(DT);
    };
    runtime.world.resource_mut::<ExpressionMenu>().toggle = true;
    runtime.step(DT);
    // Locomotion: the vignette, snap turning, reset; that one asks again.
    press(&mut runtime, pages, pages - 1);
    press(&mut runtime, 3, 1);
    press(&mut runtime, 3, 2);
    press(&mut runtime, 1, 0);
    assert_eq!(value(&runtime, 0, &package, "Hat"), 0.0);
    assert_eq!(size(&runtime), (None, 1.0));
    drop(runtime);
    let runtime = client(folder.open(), &package);
    assert_eq!(size(&runtime), (None, 1.0));
    assert_eq!(
        ["Hat", "Hue"].map(|name| value(&runtime, 0, &package, name)),
        [0.0, 0.0]
    );
    drop(runtime);
    let mut kept = folder.open();
    let desktop = Flags::default().over(Some(&mut kept), false).turning;
    let headset = Flags::default().over(Some(&mut kept), true).turning;
    assert_eq!((desktop, headset), (Some(Turning::Snap(SNAP)), None));
}

/// The words in the file, as an owner may read and change them.
#[test]
fn the_file_reads_as_it_is_meant() {
    let settings: Settings = serde_json::from_value(json!({
        "talk": "push", "speakers": "default", "turning": "smooth", "microphone": { "device": { "id": "wasapi:x", "name": "Headset" } },
        "headset": { "turning": "snap", "steering": "hand", "hands": "left" },
        "avatars": { "cd": { "trackers": [{ "role": "left_foot", "pos": [1, 2, 3], "rot": [0, 0, 0, 1] }] } },
        "items": { "ab": { "used": 2, "parts": { "back": [1, 2, 3, 4, 5, 6, 7] } } },
    }))
    .expect("settings");
    assert_eq!(
        (settings.talk, settings.speakers),
        (Some(Talk::Push), Some(Pick::Default))
    );
    let microphone = Pick::Device {
        id: "wasapi:x".into(),
        name: "Headset".into(),
    };
    assert_eq!(settings.microphone, Some(microphone));
    let h = &settings.headset;
    assert_eq!(
        (h.turning, h.steering, h.hands),
        (Some(Turn::Snap), Some(Steer::Hand), Some(Hands::Left))
    );
    assert_eq!(settings.turning, Some(Turn::Smooth));
    assert_eq!(settings.items["ab"].parts["back"], [1, 2, 3, 4, 5, 6, 7]);
    let foot = Tracker {
        role: "left_foot".into(),
        pos: [1.0, 2.0, 3.0],
        rot: [0.0, 0.0, 0.0, 1.0],
    };
    assert_eq!(settings.avatars["cd"].trackers, Some(vec![foot]));
}
