//! A desk session written and played again (ADR 0322). What needs a picture skips without a graphics device.

use std::path::{Path, PathBuf};

use civbb_client::menu::ExpressionMenu;
use civbb_client::mirror::test_mirror;
use civbb_client::package::{self, Package, generated_id};
use civbb_client::play::log::Log;
use civbb_client::play::run::{LOG, play};
use civbb_client::play::scenario::Scenario;
use civbb_client::play::watch::Watch;
use civbb_client::player::Player;
use civbb_client::recording::desk::{MARK, Pinned, Recorder, Recording, Start};
use civbb_client::scripts::test_world;
use civbb_client::settings::{Pick, Settings, Turn};
use civbb_client::view::{Config, Happened, Stage};
use civbb_format::expressions::ControlKind;
use civbb_ui::radial::Ring;
use serde_json::Value;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::drive::{config, driven};

const FRAMES: u32 = 300;
/// How far a replay may be from what was recorded, in metres (ADR 0322).
const TOLERANCE: f64 = 0.01;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("civbb-desk-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    dir
}

fn start() -> Start {
    Start {
        avatars: vec![Pinned::generated("lean")],
        key: None,
        copies: 2,
        lod: 0,
        world: Some(Pinned::generated("test")),
        mirror: None,
        turning: Turn::Smooth,
        vignette: 0.0,
        settings: Some(Settings {
            eye_height: Some(1.7),
            microphone: Some(Pick::Device {
                id: "x".into(),
                name: "Somebody's microphone".into(),
            }),
            ..Settings::default()
        }),
    }
}

/// What the viewer shows when it is started with [`start`], but for the settings.
fn shown() -> Config {
    Config {
        packages: vec![package::spawn(|| {
            let avatar = civbb_corpus::generate(&civbb_corpus::lean());
            let id = generated_id(&avatar);
            Ok(Package::named(avatar, Vec::new(), Some(id)))
        })],
        mirror: Some(test_mirror(None)),
        sounds: Some(1.0),
        ..config(2, Some(test_world(None)))
    }
}

/// Frames as a window has them: around 7 ms, with a hitch now and then.
fn lasts(frame: u32) -> f32 {
    match frame % 97 {
        96 => 0.055,
        n => 0.0055 + 0.0001 * (n * 37 % 31) as f32,
    }
}

/// The pointer on the control `name` of the menu's `page`, or of its root.
fn on(stage: &mut Stage, page: Option<&str>, name: &str) -> Happened {
    let screen = stage.size().map(|s| s as f32);
    let menu = stage.runtime().world.resource::<ExpressionMenu>();
    let mut controls = &menu.shown().expect("a menu").controls;
    if let Some(page) = page {
        let of = controls.iter().find(|c| c.name == page).expect("the page");
        let ControlKind::SubMenu(menu) = &of.kind else {
            panic!("{page} is no page")
        };
        controls = &menu.controls;
    }
    let i = controls.iter().position(|c| c.name == name).expect("the control");
    let ring = Ring::beside(screen, 0);
    let at = ring.at((ring.inner + ring.outer) / 2.0, Ring::middle(controls.len(), i));
    Happened::Cursor(at.map(f64::from))
}

/// What the player does before `frame`.
fn does(stage: &mut Stage, frame: u32) -> Vec<Happened> {
    let key = Happened::Key;
    let left = |down| Happened::Button(MouseButton::Left, down);
    match frame {
        0 => vec![
            Happened::Motion([500.0, 0.0]),
            key(KeyCode::KeyV, true),
            key(KeyCode::KeyV, false),
            key(KeyCode::KeyW, true),
        ],
        40..80 => vec![Happened::Motion([7.0, -1.0]), Happened::Motion([2.0, 0.0])],
        100 => vec![key(KeyCode::Space, true)],
        102 => vec![key(KeyCode::Space, false), key(KeyCode::ShiftLeft, true)],
        160 => vec![key(KeyCode::KeyW, false), key(KeyCode::ShiftLeft, false)],
        170 => vec![Happened::Resized([400, 300])],
        180 => vec![Happened::Resized([0, 0]), Happened::Resized([400, 300])],
        190 => vec![key(KeyCode::Tab, true), key(KeyCode::Tab, false)],
        200 => vec![on(stage, None, "Locomotion"), left(true)],
        202 => vec![left(false)],
        210 => vec![on(stage, Some("Locomotion"), "Fly"), left(true)],
        212 => vec![left(false)],
        220 => vec![key(KeyCode::Tab, true), key(KeyCode::Tab, false)],
        230 => vec![key(MARK, true), key(MARK, false)],
        250 => vec![Happened::Focused(false)],
        _ => Vec::new(),
    }
}

/// Records [`does`] into `dir`; the recording's path and the session's log, or `None` without a device.
fn session(dir: &Path) -> Option<(PathBuf, String)> {
    let recorder = Recorder::new(dir, start()).expect("a file");
    let path = recorder.path().to_owned();
    let mut recorder = Some(recorder);
    let (mut watch, mut log, mut time) = (Watch::default(), Log::new(Vec::new()), 0.0);
    let ran = driven(shown(), |stage| {
        let frame = stage.frame();
        if let Some(recorder) = recorder.take() {
            stage.record(recorder);
            // As the settings have it.
            stage.runtime().world.resource_mut::<Player>().eye_height = Some(1.7);
        }
        log.at_time(frame, time);
        watch.look(stage.runtime(), &mut log);
        if frame == FRAMES {
            return false;
        }
        for happened in does(stage, frame) {
            stage.happens(happened);
        }
        stage.lasts(lasts(frame));
        time += f64::from(lasts(frame));
        true
    });
    let log = String::from_utf8(log.finish().expect("written")).expect("text");
    ran.then_some((path, log))
}

fn scenario(recording: &Path, more: &str) -> Result<Scenario, String> {
    let file = recording.display().to_string().replace('\\', "/");
    Scenario::read(&format!("desk = \"{file}\"\n{more}"))
}

fn lines(log: &str) -> Vec<Value> {
    log.lines()
        .map(|l| serde_json::from_str(l).expect("a JSON line"))
        .collect()
}

#[test]
fn a_session_is_played_again() {
    let dir = folder("again");
    let Some((recording, was)) = session(&dir) else { return };
    let more = r#"
        pictures = [0.5, 2.0]
        expect = [{ who = "player", key = "flying", is = 1, at = "mark-1" }]
    "#;
    let scenario = scenario(&recording, more).expect("a scenario");
    let out = dir.join("out");
    let played = play(&scenario, "again", &out, false).expect("set up");
    assert_eq!((played.failed, played.frames), (vec![], FRAMES));
    let log = std::fs::read_to_string(out.join(LOG)).expect("a log");

    // All that the player, the avatars, the scripts and the menu did is the same line by line.
    let own = |v: &Value| ["replay", "input", "client"].iter().all(|w| v["who"] != *w);
    let is: Vec<Value> = lines(&log).into_iter().skip(1).filter(own).collect();
    let was = lines(&was);
    for (is, was) in is.iter().zip(&was) {
        assert_eq!(is, was);
    }
    assert_eq!(is.len(), was.len());
    let flies = |v: &&Value| v["key"] == "flying" && v["value"] == 1.0;
    assert!(is.iter().any(|v| flies(&v)), "the menu was not clicked");

    let all = lines(&log);
    let events = |name: &str| all.iter().filter(|v| v["event"] == name).count();
    let told = ["key", "button", "size", "focus", "mark"].map(events);
    assert_eq!(told, [14, 4, 3, 1, 1]);
    let mark = all.iter().find(|v| v["event"] == "mark").expect("a mark");
    assert_eq!((&mark["f"], &mark["name"]), (&230.into(), &"mark-1".into()));
    let drift = all.iter().filter(|v| v["key"] == "drift");
    let drift: Vec<f64> = drift.map(|v| v["value"].as_f64().expect("metres")).collect();
    assert!(!drift.is_empty() && drift.iter().all(|d| *d < TOLERANCE), "{drift:?}");

    // The pictures are as large as the window was.
    let sizes = std::fs::read_dir(&out).expect("pictures").flatten();
    let sizes = sizes.filter(|e| e.path().extension().is_some_and(|x| x == "png"));
    let mut sizes: Vec<_> = sizes
        .map(|e| image::image_dimensions(e.path()).expect("a picture"))
        .collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [(320, 240), (400, 300)]);
    std::fs::remove_dir_all(dir).expect("removed");
}

/// A recording made without a viewer: a key and a second of frames.
fn written(dir: &Path, start: Start) -> PathBuf {
    let mut recorder = Recorder::new(dir, start).expect("a file");
    recorder.happened(&Happened::Key(KeyCode::KeyW, true));
    for _ in 0..100 {
        recorder
            .frame(0.01, &Player::default(), [64, 64], None)
            .expect("written");
    }
    recorder.path().to_owned()
}

#[test]
fn a_recording_cut_off_is_read_up_to_there() {
    let dir = folder("cut");
    let text = std::fs::read_to_string(written(&dir, start())).expect("the recording");
    let whole = Recording::read(&text).expect("read");
    assert_eq!(whole.frames.len(), 100);
    assert_eq!(whole.frames[0].did, [Happened::Key(KeyCode::KeyW, true)]);
    let cut = Recording::read(&text[..text.len() - 4]).expect("read");
    assert_eq!(cut.frames, whole.frames[..99]);
    // Only the end may be cut.
    let broken = text.replacen("{\"dt\":0.01}\n", "{\"dt\":0.0\n", 1);
    assert!(Recording::read(&broken).expect_err("broken").starts_with("line 3"));
    for bad in [
        "",
        "{}",
        "{\"t\":0}",
        text.lines().next().expect("a header"),
        &text.replacen("0.01", "9.0", 1),
        &text.replacen("KeyW", "KeyÄ", 1),
        &text.replacen("[64,64]", "[64,0]", 1),
    ] {
        assert!(Recording::read(bad).is_err(), "{bad:.80}");
    }
    assert!(!text.contains("Somebody"), "a device's name");
    std::fs::remove_dir_all(dir).expect("removed");
}

#[test]
fn a_missing_or_changed_avatar_is_named() {
    let dir = folder("missing");
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("gone.civpkg");
    std::fs::write(&file, "an avatar").expect("written");
    let start = Start {
        avatars: vec![Pinned::file(&file.to_string_lossy()).expect("there")],
        key: Some("key.pub".into()),
        ..start()
    };
    let recording = written(&dir, start);
    let scenario = scenario(&recording, "").expect("a scenario");
    let why = || play(&scenario, "missing", &dir.join("out"), false).expect_err("it can't be shown");
    std::fs::write(&file, "another").expect("written");
    let changed = why();
    assert!(
        changed.contains("gone.civpkg") && changed.contains("not the file"),
        "{changed}"
    );
    std::fs::remove_file(&file).expect("removed");
    let missing = why();
    assert!(missing.contains("gone.civpkg"), "{missing}");
    std::fs::remove_dir_all(dir).expect("removed");
}

#[test]
fn a_recording_says_what_is_shown() {
    let dir = folder("says");
    let recording = written(&dir, start());
    let read = scenario(&recording, "").expect("a scenario");
    assert_eq!((read.avatars, read.copies), (vec!["lean".to_owned()], 2));
    assert_eq!((read.world.as_deref(), read.size), (Some("test"), [64, 64]));
    for more in ["avatars = [\"lean\"]", "size = [64, 64]", "steps = [\"jump\"]"] {
        let why = scenario(&recording, more).expect_err(more);
        assert!(why.contains("beside `desk`"), "{why}");
    }
    std::fs::remove_dir_all(dir).expect("removed");
}
