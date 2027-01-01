//! Scenarios played through the assembled viewer (`play::run`, ADR 0312). Skips without a graphics device.

use std::path::{Path, PathBuf};

use civbb_client::play::judge::{judged, missing};
use civbb_client::play::run::{LOG, Played, play};
use civbb_client::play::scenario::Scenario;
use civbb_format::package::{ContentKind, Header};
use civbb_format::state::{Entry, EntryKind, Platform};
use civbb_format::{BlobId, Document, FORMAT_VERSION, Package, SigningKey};
use serde_json::Value;

/// False, and said, without a graphics device.
pub(crate) fn device() -> bool {
    match civbb_render::Renderer::headless(false, 64, 64) {
        Ok(_) => true,
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
            eprintln!("skipped: {e}");
            false
        }
        Err(e) => panic!("{e}"),
    }
}

/// A folder of this test's own.
pub(crate) fn folder(test: &str) -> PathBuf {
    std::env::temp_dir().join(format!("civbb-play-{test}-{}", std::process::id()))
}

/// Plays `text` into a folder of its own; `None` without a device.
pub(crate) fn played(test: &str, text: &str) -> Option<(Played, String, Vec<Value>, PathBuf)> {
    if !device() {
        return None;
    }
    let scenario = Scenario::read(text).expect("a scenario");
    let out = folder(test);
    let played = play(&scenario, "test", &out, false).expect("set up");
    let log = std::fs::read_to_string(out.join(LOG)).expect("a log");
    let lines = log.lines().map(|l| serde_json::from_str(l).expect("a JSON line"));
    let lines = lines.collect();
    Some((played, log, lines, out))
}

/// The values of `who`'s `key`, each with its frame.
pub(crate) fn values<'a>(lines: &'a [Value], who: &str, key: &str) -> Vec<(u64, &'a Value)> {
    let of = lines.iter().filter(|l| l["who"] == who && l["key"] == key);
    of.map(|l| (l["f"].as_u64().expect("a frame"), &l["value"])).collect()
}

/// The frame in which `step n` was done.
pub(crate) fn done(lines: &[Value], n: u32) -> u64 {
    let who = format!("step {n}");
    let line = lines.iter().find(|l| l["who"] == who.as_str() && l["event"] == "done");
    line.and_then(|l| l["f"].as_u64())
        .unwrap_or_else(|| panic!("{who} is not done"))
}

/// The value that held in `frame`.
pub(crate) fn held<'a>(lines: &'a [Value], who: &str, key: &str, frame: u64) -> &'a Value {
    let before = values(lines, who, key).into_iter().take_while(|v| v.0 <= frame);
    before.last().unwrap_or_else(|| panic!("{who} has no {key}")).1
}

fn place(value: &Value) -> [f64; 2] {
    [0, 2].map(|k| value[k].as_f64().expect("a number"))
}

const RAW: &str = r#"
avatars = ["lean"]
world = "test"
size = [64, 64]
rate = 30
steps = [
  { view = "first" }, "jump", { turn = { by = 90 } },
  { key = { press = "Tab" } }, { wait = 0.2 }, { key = { press = "Tab" } }, { wait = 0.2 },
  { walk = { by = [0, 1], for = 1 } }, { menu = ["Page 0", "Prop_0"] },
]
"#;

#[test]
fn a_scenario_played_twice_gives_the_same_log() {
    let Some(first) = played("twice-a", RAW) else { return };
    let second = played("twice-b", RAW).expect("a device");
    assert!(first.0.failed.is_empty(), "{:?}", first.0.failed);
    assert_eq!(first.1, second.1);
    let open: Vec<f64> = values(&first.2, "menu", "open")
        .into_iter()
        .filter_map(|v| v.1.as_f64())
        .collect();
    assert_eq!(open, [0.0, 1.0, 0.0, 1.0, 0.0]);
    done(&first.2, 9);
}

#[test]
fn steps_do_what_they_say() {
    let text = r#"
avatars = ["lean"]
copies = 2
size = [64, 64]
rate = 30
steps = [
  { walk = { to = [2, 3] } }, { wait = 0.5 },
  { turn = { towards = 2 } }, { wait = 0.2 },
  { turn = { to = 0 } }, { wait = 0.5 },
  { walk = { by = [0, 1], for = 1 } }, { wait = 0.5 },
  { key = { hold = "KeyW" } }, { wait = 1 }, { key = { release = "KeyW" } }, { wait = 0.5 },
]
"#;
    let Some((run, _, lines, _)) = played("steps", text) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let at = |step| place(held(&lines, "player", "at", done(&lines, step)));
    let [x, z] = at(2);
    assert!((x - 2.0).hypot(z - 3.0) <= 0.07, "{x} {z}");
    let other = place(held(&lines, "avatar 2", "at", done(&lines, 4)));
    let heading = (other[0] - x).atan2(other[1] - z).to_degrees();
    let yaw = held(&lines, "player", "yaw", done(&lines, 4)).as_f64().expect("yaw");
    // Written to a degree.
    assert!(
        ((yaw - heading + 540.0) % 360.0 - 180.0).abs() <= 1.0,
        "{yaw} {heading}"
    );
    let went = |a: [f64; 2], b: [f64; 2]| [b[0] - a[0], b[1] - a[1]];
    let (by, key) = (went(at(6), at(8)), went(at(8), at(12)));
    assert!(by[1] > 0.5, "{by:?}");
    assert!((by[0] - key[0]).hypot(by[1] - key[1]) <= 0.07, "{by:?} {key:?}");
}

#[test]
fn a_held_body_turns_its_view() {
    let text = r#"
avatars = ["lean"]
world = "test"
size = [64, 64]
rate = 30
steps = [
  { view = "first" }, { walk = { to = [0, -2.3] } }, "sit",
  { turn = { by = 60 } }, { turn = { by = -100 } }, { turn = { to = 30 } }, "sit",
  "floor_pose", "floor_pose", { turn = { by = 85 } },
]
"#;
    let Some((run, _, lines, _)) = played("held", text) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let looks = |step| {
        let of = |key| {
            held(&lines, "player", key, done(&lines, step))
                .as_f64()
                .expect("degrees")
        };
        (of("yaw") + of("aside")).rem_euclid(360.0)
    };
    // Each is written to a degree.
    for (step, want) in [(4, 60.0), (5, 320.0), (6, 30.0), (10, 115.0)] {
        assert!(
            (looks(step) - want).abs() <= 2.0,
            "step {step}: {}, not {want}",
            looks(step)
        );
    }
}

#[test]
fn a_step_that_cannot_be_done_fails_the_run() {
    let start = "avatars = [\"lean\"]\nsize = [64, 64]\nrate = 30\n";
    let fails = |test: &str, rest: &str, named: &[&str]| {
        let (run, _, lines, _) = played(test, &format!("{start}{rest}"))?;
        let why = run.failed.join("; ");
        assert!(run.failed.len() == 1 && named.iter().all(|n| why.contains(n)), "{why}");
        assert!(lines.iter().any(|l| l["event"] == "failed"), "{why}");
        Some(())
    };
    let wall = "world = \"test\"\nsteps = [{ walk = { to = [0, 200] } }]";
    if fails("wall", wall, &["step 1 (walk to [0, 200])", "blocked at ["]).is_none() {
        return;
    }
    fails("fly", "steps = [\"fly\"]", &["step 1 (fly)", "nothing changed"]);
    let sit = "world = \"test\"\nsteps = [\"sit\"]";
    fails("sit", sit, &["step 1 (sit)", "nothing changed"]);
    fails(
        "limit",
        "limit = 1\nsteps = [{ wait = 100 }]",
        &["step 1 (wait 100)", "limit of 1 s"],
    );
    let real = "real_limit = 0.001\nsteps = [{ wait = 100 }]";
    fails("real", real, &["step 1 (wait 100)", "wall time"]);
}

/// A file of `scenarios/`, by its name.
pub(crate) fn file(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios").join(name);
    std::fs::read_to_string(&path).expect("a scenario's file")
}

/// Plays `scenarios/<name>.toml` and judges it: nothing fails, and nothing is a known bug.
pub(crate) fn passes(name: &str) {
    if !device() {
        return;
    }
    let scenario = Scenario::read(&file(&format!("{name}.toml"))).expect("a scenario");
    let out = folder(name);
    let run = judged(&scenario, name, &out, false).expect("set up");
    assert_eq!(run.played.failed, Vec::<String>::new(), "{}", out.display());
    assert_eq!(run.verdict.failed, [], "{}", out.display());
    assert_eq!((run.verdict.known.len(), run.verdict.unchecked), (0, 0));
}

/// #178.
#[test]
fn eyes() {
    passes("eyes");
}

#[test]
fn crouch() {
    passes("crouch");
}

#[test]
fn floor_poses() {
    passes("floor_poses");
}

#[test]
fn every_scenario_can_be_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios");
    let files = std::fs::read_dir(folder).expect("the folder");
    for entry in files {
        let name = entry.expect("a file").file_name().to_string_lossy().into_owned();
        if let Err(why) = Scenario::read(&file(&name)) {
            panic!("{name}: {why}");
        }
    }
}

#[test]
fn a_file_that_is_not_in_the_repo_is_named() {
    let text = "avatars = [\"lean\", \"out/none.civpkg\"]\nkey = \"out/none.key\"";
    let scenario = Scenario::read(text).expect("a scenario");
    assert_eq!(missing(&scenario).as_deref(), Some("out/none.civpkg"));
    let other = Scenario::read("avatars = [\"lean\"]\nworld = \"test\"").expect("a scenario");
    assert_eq!(missing(&other), None);
}

#[test]
fn a_failed_expectation_is_played_again() {
    if !device() {
        return;
    }
    let start = "avatars = [\"eyes\"]\nsize = [64, 64]\nrate = 30\nsteps = [{ wait = 1 }]\n";
    let read = |expect: &str| Scenario::read(&format!("{start}expect = [{expect}]")).expect("a scenario");
    let out = folder("again");
    let early = read(r#"{ who = "avatars", event = "blink", to = 0.1 }"#);
    let run = judged(&early, "test", &out, false).expect("set up");
    let failed: Vec<&str> = run.verdict.failed.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(
        failed,
        ["expect 1: expected at least 1 blink, found none by avatar 1, 0 s to 0.1 s"]
    );
    let around = out.join("around");
    assert_eq!(run.around.as_deref(), Some(around.as_path()));
    // 0.2 s before and after 0, 0.03 and 0.1 s; frame 0 draws nothing.
    for frame in [1, 3, 6, 7, 9] {
        let picture = around.join(format!("{frame}-at.png"));
        assert!(picture.is_file(), "{}", picture.display());
    }
    let late = read(r#"{ who = "avatars", event = "blink", most = 9 }"#);
    let run = judged(&late, "test", &out, false).expect("set up");
    assert_eq!((run.verdict.failed.len(), run.around), (0, None));
    assert!(!around.exists());
    // A file of the user's where the second run would write is said to be it, not a run that went differently.
    std::fs::create_dir_all(&around).expect("a directory");
    std::fs::write(around.join("9-at.png"), "theirs").expect("written");
    let run = judged(&early, "test", &out, false).expect("set up");
    let failed: Vec<&str> = run.verdict.failed.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(failed.len(), 2, "{failed:?}");
    assert!(failed[1].contains("9-at.png is there"), "{failed:?}");
    assert_eq!(std::fs::read(around.join("9-at.png")).expect("there"), b"theirs");
}

/// A picture of the run.
fn picture(out: &Path, file: &str) -> image::RgbaImage {
    let path = out.join(file);
    image::open(&path).unwrap_or_else(|e| panic!("{file}: {e}")).to_rgba8()
}

/// How many pixels differ.
fn apart(a: &image::RgbaImage, b: &image::RgbaImage) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    a.pixels().zip(b.pixels()).filter(|(a, b)| a != b).count()
}

/// The file of the picture `name`, as the log has it.
fn file_of(lines: &[Value], name: &str) -> String {
    let end = format!("-{name}.png");
    let mut files = lines.iter().filter_map(|l| l["file"].as_str());
    let file = files.find(|f| f.ends_with(&end));
    file.unwrap_or_else(|| panic!("no picture {name}")).to_owned()
}

#[test]
fn pictures_are_of_their_time() {
    let text = r#"
avatars = ["lean"]
size = [160, 90]
rate = 30
pictures = [0.0, 0.5, 3.0]
steps = [
  { wait = 0.5 }, { picture = "before" },
  { walk = { by = [1, 0], for = 0.5 } }, { picture = "after" },
  { turn = { by = 90 } }, { picture = "turned" },
]
"#;
    let Some((run, _, lines, out)) = played("pictures", text) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let mut told = Vec::new();
    for line in lines.iter().filter(|l| l["event"] == "picture") {
        let file = line["file"].as_str().expect("a file").to_owned();
        assert!(file.starts_with(&format!("{}-", line["f"])), "{line}");
        told.push(file);
    }
    for timed in ["1-at.png", "15-at.png", "90-at.png"] {
        assert!(told.iter().any(|f| f == timed), "{timed} is not in {told:?}");
    }
    assert_eq!(run.pictures as usize, told.len());
    let there = std::fs::read_dir(&out).expect("the run folder");
    let mut there: Vec<String> = there
        .map(|e| e.expect("an entry").file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".png"))
        .collect();
    there.sort();
    told.sort();
    assert_eq!(there, told);
    // The steps were done long before the last picture.
    assert!(done(&lines, 6) < 90, "{}", done(&lines, 6));
    let [before, after, turned] = ["before", "after", "turned"].map(|n| picture(&out, &file_of(&lines, n)));
    assert_eq!(before.dimensions(), (160, 90));
    assert_eq!(apart(&picture(&out, "15-at.png"), &before), 0);
    for (a, b, what) in [
        (&before, &after, "the walk"),
        (&after, &turned, "the turn"),
        (&before, &turned, "both"),
    ] {
        assert!(apart(a, b) > 0, "{what} can't be seen");
    }
}

#[test]
fn raw_mouse_and_focus_do_what_the_windows_do() {
    let text = r#"
avatars = ["lean"]
size = [64, 64]
rate = 30
steps = [
  { wait = 0.1 }, { picture = "start" }, { wait = 0.1 }, { picture = "still" },
  { mouse = { to = [10, 10] } }, { mouse = { hold = "left" } }, { mouse = { to = [60, 10] } },
  { mouse = { release = "left" } }, { wait = 0.1 }, { picture = "dragged" },
  { mouse = { wheel = 3 } }, { wait = 0.1 }, { picture = "zoomed" },
  { view = "first" }, { mouse = { motion = [200, 0] } }, { wait = 0.1 },
  { key = { hold = "KeyW" } }, { wait = 0.5 }, { focus = false }, { wait = 0.5 },
]
"#;
    let Some((run, _, lines, out)) = played("raw", text) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let [start, dragged, zoomed] = ["start", "dragged", "zoomed"].map(|n| picture(&out, &file_of(&lines, n)));
    let still = picture(&out, &file_of(&lines, "still"));
    let by_itself = apart(&start, &still);
    assert!(apart(&still, &dragged) > by_itself, "the drag did not turn the orbit");
    assert!(apart(&dragged, &zoomed) > by_itself, "the wheel did not zoom");
    let player = |key, step| held(&lines, "player", key, done(&lines, step)).as_f64().expect(key);
    let yaw = player("yaw", 16);
    assert!((yaw + 28.6).abs() <= 1.5, "{yaw}");
    assert!(player("speed", 18) > 0.5, "the key did not walk");
    assert_eq!(player("speed", 20), 0.0, "the key is held without the focus");
    let mut inputs: Vec<&str> = Vec::new();
    for line in lines.iter().filter(|l| l["who"] == "input") {
        let event = line["event"].as_str().expect("an event");
        if !inputs.contains(&event) {
            inputs.push(event);
        }
    }
    assert_eq!(inputs, ["cursor", "button", "wheel", "motion", "key", "focus"]);
}

/// Writes `document` as `<name>.civpkg` into `dir`, signed by the key in `key` there.
fn packed(dir: &Path, name: &str, kind: ContentKind, document: &Document) -> PathBuf {
    let header = Header {
        format_version: FORMAT_VERSION,
        compiler: "test".into(),
        kind,
        platform: civbb_format::package::Platform::Desktop,
        root: BlobId([0; 32]),
        cost: None,
    };
    let package = Package {
        header,
        blobs: Default::default(),
    };
    let key = SigningKey::from_bytes(&[3; 32]);
    let path = dir.join(format!("{name}.civpkg"));
    std::fs::write(&path, package.with_document(document).encode_signed(&key)).expect("the package is written");
    let public: String = (key.verifying_key().as_bytes().iter())
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(dir.join("key"), public).expect("the key is written");
    path
}

#[test]
fn packages_and_their_poses_are_played() {
    let dir = std::env::temp_dir().join(format!("civbb-play-packed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    for p in [Platform::GestureLeft, Platform::GestureRight] {
        avatar.state.entries.push(Entry::new(p.name(), p.kind(), 0.0));
    }
    let pose = Entry::new(civbb_anim::defaults::POSE, EntryKind::Int, 0.0);
    avatar.state.entries.push(pose);
    let avatar = packed(&dir, "posing", ContentKind::Avatar, &avatar);
    let world = packed(&dir, "hall", ContentKind::World, &civbb_corpus::world());
    let text = format!(
        r#"
avatars = ['{}']
key = '{}'
world = '{}'
copies = 2
size = [64, 64]
rate = 30
steps = [
  {{ gesture = {{ left = 2, right = 5 }} }}, {{ gesture = {{ left = 0 }} }},
  {{ scale = 0.5 }}, {{ scale = 2 }},
  "crouch", "prone", "prone",
  "floor_pose", "floor_pose", "floor_pose",
  "fly", "fly",
  {{ walk = {{ to = [0, -2.4] }} }}, "sit", "sit",
  {{ walk = {{ before = 2, away = 1, aside = 0.5 }} }}, {{ wait = 0.2 }},
]
"#,
        avatar.display(),
        dir.join("key").display(),
        world.display()
    );
    let Some((run, log, lines, _)) = played("packages", &text) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let is = |step, who: &str, key: &str, value: Value| {
        let now = held(&lines, who, key, done(&lines, step));
        let same = match (now.as_f64(), value.as_f64()) {
            (Some(a), Some(b)) => a == b,
            _ => *now == value,
        };
        assert!(same, "after step {step} {who}'s {key} is {now}, not {value}");
    };
    let [left, right] = [Platform::GestureLeft, Platform::GestureRight].map(|p| format!("param {}", p.name()));
    is(1, "avatar 1", &left, 2.into());
    is(1, "avatar 1", &right, 5.into());
    is(2, "avatar 1", &left, 0.into());
    is(2, "avatar 1", &right, 5.into());
    is(3, "player", "scale", 0.5.into());
    is(4, "player", "scale", 1.into());
    is(5, "player", "posture", "crouching".into());
    is(6, "player", "posture", "prone".into());
    is(7, "player", "posture", "standing".into());
    is(8, "player", "floor_pose", "sitting".into());
    is(9, "player", "floor_pose", "lying".into());
    is(10, "player", "floor_pose", Value::Null);
    is(11, "player", "flying", 1.into());
    is(12, "player", "flying", 0.into());
    is(14, "player", "seated", 1.into());
    is(15, "player", "seated", 0.into());
    let end = done(&lines, 17);
    let [x, z] = place(held(&lines, "avatar 2", "at", end));
    let [px, pz] = place(held(&lines, "player", "at", end));
    let off = (px - x - 0.5).hypot(pz - z - 1.0);
    assert!(off <= 0.07, "[{px}, {pz}] before [{x}, {z}]");
    assert_eq!(lines[0]["avatars"], serde_json::json!(["posing", "posing"]));
    let folder = dir.file_name().expect("a name").to_string_lossy();
    assert!(!log.contains(&*folder), "a path is in the log");
    std::fs::remove_dir_all(&dir).expect("the directory goes");
}

#[test]
fn a_run_clears_only_its_own_files() {
    let out = folder("clears/out");
    std::fs::create_dir_all(&out).expect("a directory");
    let kept = ["mine.png", "2024-party.png", "../out.png"];
    let earlier = ["7-old.png", "walk.mp4"];
    let write = |log: &str| {
        for file in earlier.iter().chain(&kept) {
            std::fs::write(out.join(file), "old").expect("written");
        }
        std::fs::write(out.join(LOG), log).expect("written");
    };
    let named: String = ["7-old.png", "walk.mp4", "../out.png"]
        .iter()
        .map(|f| format!("{{\"f\":1,\"who\":\"client\",\"event\":\"picture\",\"file\":\"{f}\"}}\nbroken\n"))
        .collect();
    let text = "avatars = [\"lean\"]\nsize = [64, 64]\nrate = 30\nsteps = [{ wait = 0.03 }]";
    write(&format!("{{\"format\":1}}\n{named}"));
    let Some((run, log, ..)) = played("clears/out", text) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert!(log.starts_with("{\"format\":1"), "{log}");
    for file in earlier {
        assert!(!out.join(file).exists(), "{file} of an earlier run is left");
    }
    for file in kept {
        assert!(out.join(file).exists(), "{file} is gone");
    }
    // A log that isn't ours names nothing.
    write("old");
    let (again, ..) = played("clears/out", text).expect("a device");
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    for file in earlier.iter().chain(&kept) {
        assert!(out.join(file).exists(), "{file} is gone");
    }
}

#[test]
fn a_picture_is_taken_by_every_camera() {
    let start = "avatars = [\"eyes\"]\ncopies = 2\nsize = [160, 120]\nrate = 30\npictures = [0.2]\n\
                 steps = [{ wait = 0.5 }, { picture = \"near\" }]\n";
    let cameras = "cameras = [{ name = \"face\", frame = \"head\", of = 2 }, { name = \"behind\", view = \"third\" }]";
    let Some((run, _, lines, out)) = played("cameras", &format!("{start}{cameras}")) else {
        return;
    };
    let (plain, plain_log, _, plain_out) = played("cameras-without", start).expect("a device");
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert!(plain.failed.is_empty(), "{:?}", plain.failed);
    let logged = |lines: &[Value]| -> Vec<String> {
        let files = lines.iter().filter(|l| l["event"] == "picture");
        files.map(|l| l["file"].as_str().expect("a file").to_owned()).collect()
    };
    let near = done(&lines, 2);
    let own = ["6-at".to_owned(), format!("{near}-near")];
    let all: Vec<String> = (own.iter())
        .flat_map(|n| ["", "-face", "-behind"].map(|c| format!("{n}{c}.png")))
        .collect();
    assert_eq!(logged(&lines), all);
    assert_eq!(run.pictures, 6);
    let pixels = |folder: &PathBuf, file: &str| image::open(folder.join(file)).expect(file).to_rgba8();
    for name in &own {
        let file = format!("{name}.png");
        assert_eq!(pixels(&out, &file), pixels(&plain_out, &file), "{file}");
        for camera in ["face", "behind"] {
            let other = pixels(&out, &format!("{name}-{camera}.png"));
            assert!(other != pixels(&out, &file), "{camera}");
        }
    }
    let parsed: Vec<Value> = (plain_log.lines())
        .map(|l| serde_json::from_str(l).expect("a JSON line"))
        .collect();
    assert_eq!(logged(&parsed), own.map(|n| format!("{n}.png")));
}

/// Two `eyes` avatars and a camera on the eyes of the second, over a blink of it.
const BLINK: &str = "avatars = [\"eyes\"]\ncopies = 2\nsize = [160, 120]\nrate = 30\n\
                     cameras = [{ name = \"eyes2\", frame = \"eyes\", of = 2 }]\nsteps = [{ wait = 7 }]\n";

/// The lines of the run's `diffs.jsonl`.
fn diffs(out: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(out.join("diffs.jsonl")).expect("diffs.jsonl");
    text.lines()
        .map(|l| serde_json::from_str(l).expect("a JSON line"))
        .collect()
}

/// The part of `avatar 2` with `material` in a line of `diffs.jsonl`.
fn part<'a>(line: &'a Value, material: &str) -> &'a Value {
    let parts = line["parts"].as_array().expect("parts");
    let found = parts
        .iter()
        .find(|p| p["who"] == "avatar 2" && p["material"] == material);
    found.unwrap_or_else(|| panic!("no {material} in {line}"))
}

/// Four frames apart with `avatar 2`'s eyes open and then shut, and four with them open: in frames, out of a run.
fn blink_and_quiet(lines: &[Value]) -> [[u64; 2]; 2] {
    let lids = values(lines, "avatar 2", "lids");
    let largest = |a: (u64, f64), (f, v): (u64, &Value)| {
        let v = v.as_f64().expect("a number");
        if v > a.1 { (f, v) } else { a }
    };
    let (shut, most) = lids.iter().copied().fold((0, 0.0), largest);
    assert!(most >= 0.9 && shut > 4, "{lids:?}");
    let still = |from: &u64| {
        let written = lids.iter().any(|&(f, _)| (from - 10..=from + 5).contains(&f));
        let open = held(lines, "avatar 2", "lids", *from).as_f64() == Some(0.0);
        !written && open
    };
    let quiet = (20..200).find(still).expect("four frames without a blink");
    [[shut - 4, shut], [quiet, quiet + 4]]
}

#[test]
fn a_blink_is_found_by_its_difference() {
    let Some((run, _, lines, _)) = played("blink", BLINK) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let pairs = blink_and_quiet(&lines);
    let diff = |name: &str, frames: [u64; 2]| {
        let [a, b] = frames.map(|f| f as f64 / 30.0);
        format!("{{ name = \"{name}\", between = [{a}, {b}], camera = \"eyes2\" }}")
    };
    let text = format!(
        "{BLINK}diffs = [{}, {}]",
        diff("blink", pairs[0]),
        diff("quiet", pairs[1])
    );
    let (run, log, again, out) = played("blink", &text).expect("a device");
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let found = diffs(&out);
    let of = |name: &str| found.iter().find(|l| l["diff"] == name).expect(name);
    for (name, frames) in ["blink", "quiet"].into_iter().zip(pairs) {
        assert_eq!([&of(name)["from"], &of(name)["to"]], frames, "{name}");
        assert_eq!(of(name)["camera"], "eyes2");
        assert!(out.join(format!("{}-diff-{name}.png", frames[1])).is_file());
    }
    let share = |name: &str, material: &str| part(of(name), material)["share"].as_f64().expect("a share");
    assert!(share("blink", "EyeWhite") > 0.8, "{}", of("blink"));
    assert!(
        part(of("blink"), "Pupil")["changed"].as_u64() > Some(0),
        "{}",
        of("blink")
    );
    assert!(share("quiet", "EyeWhite") < 0.1, "{}", of("quiet"));
    let without_pictures = |lines: &[Value]| -> Vec<Value> {
        let others = lines.iter().filter(|l| l["event"] != "picture");
        others.cloned().collect()
    };
    assert_eq!(without_pictures(&lines), without_pictures(&again), "{log}");
    let (_, _, _, out) = played("blink", BLINK).expect("a device");
    assert!(!out.join("diffs.jsonl").exists());

    let white = "who = \"avatar 2\", material = \"EyeWhite\", least = 0.5";
    let judge = |name: &str| {
        let scenario = Scenario::read(&format!("{text}\nexpect = [{{ diff = \"{name}\", {white} }}]"));
        judged(&scenario.expect("a scenario"), "test", &folder("blink"), false).expect("set up")
    };
    let run = judge("blink");
    assert_eq!((run.verdict.failed.len(), run.around), (0, None));
    let run = judge("quiet");
    let failed: Vec<&str> = run.verdict.failed.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(
        failed,
        ["expect 1: `quiet`: expected at least 0.5 of avatar 2 EyeWhite to change, found 0.0000"]
    );
    let around = run.around.expect("played again");
    for frame in pairs[1] {
        assert!(around.join(format!("{frame}-at.png")).is_file(), "{frame}");
    }
}

#[test]
fn diffs_take_pictures_by_name() {
    let start = "avatars = [\"eyes\"]\ncopies = 2\nsize = [160, 120]\nrate = 30\n\
                 cameras = [{ name = \"face\", frame = \"head\", of = 2 }]\n\
                 steps = [{ wait = 0.2 }, { picture = \"a\" }, { turn = { by = 40 } }, { picture = \"b\" }]\n";
    let compared = "diffs = [{ name = \"own\", between = [\"a\", \"b\"] },\n\
                    { name = \"face\", between = [\"a\", \"b\"], camera = \"face\" }]";
    let Some((run, _, lines, out)) = played("named", &format!("{start}{compared}")) else {
        return;
    };
    let (plain, _, plain_lines, plain_out) = played("named-without", start).expect("a device");
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert!(plain.failed.is_empty(), "{:?}", plain.failed);
    for name in ["a", "b"] {
        for end in ["", "-face"] {
            let file = file_of(&plain_lines, &format!("{name}{end}"));
            assert_eq!(picture(&out, &file), picture(&plain_out, &file), "{file}");
        }
    }
    let logged: Vec<&str> = lines.iter().filter_map(|l| l["file"].as_str()).collect();
    for name in ["diff-own", "diff-face"] {
        assert_eq!(logged.iter().filter(|f| f.contains(name)).count(), 1, "{logged:?}");
        assert!(out.join(file_of(&lines, name)).is_file());
    }
    assert_eq!((logged.len(), run.pictures), (6, 6));
    let found = diffs(&out);
    assert_eq!(found[0]["camera"], Value::Null);
    assert_eq!(found[1]["camera"], "face");
    assert!(found[0]["share"].as_f64() > Some(0.0), "{}", found[0]);
}

#[test]
fn a_run_played_again_lasts_as_long_as_the_first() {
    if !device() {
        return;
    }
    // Something late keeps the first run going past its last step, a blink of `eyes` in between.
    let mut found = Vec::new();
    for (test, late) in [
        ("late-diff", "diffs = [{ name = \"late\", between = [5.5, 6.0] }]"),
        ("late-picture", "pictures = [6.0]"),
    ] {
        let text = format!(
            "avatars = [\"eyes\"]\nsize = [64, 64]\nrate = 30\nsteps = [{{ wait = 0.5 }}]\n{late}\n\
             expect = [{{ who = \"avatars\", event = \"blink\", to = 0.1 }}]"
        );
        let scenario = Scenario::read(&text).expect("a scenario");
        let run = judged(&scenario, "test", &folder(test), false).expect("set up");
        assert_eq!(run.played.frames, 180, "{test}");
        assert!(run.around.is_some(), "{test}");
        found.extend(run.verdict.failed.iter().map(|f| format!("{test}: {}", f.text)));
    }
    let only = "expect 1: expected at least 1 blink, found none by avatar 1, 0 s to 0.1 s";
    assert_eq!(found, [format!("late-diff: {only}"), format!("late-picture: {only}")]);
}

#[test]
fn a_blink_is_in_its_curve() {
    let scene = BLINK.replace("wait = 7", "wait = 1");
    let curve = |who: &str, part: &str| format!("{scene}curves = [{{ name = \"lids\", {who}, {part} }}]");
    let who = "camera = \"eyes2\", who = \"avatar 2\"";
    let Some((run, _, lines, out)) = played("curve", &curve(who, "material = \"EyeWhite\"")) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let csv = std::fs::read_to_string(out.join("lids.csv")).expect("lids.csv");
    let mut rows = csv.lines();
    assert_eq!(rows.next(), Some("frame,t,pixels,red,green,blue,brightness"));
    let rows: Vec<(u64, u32)> = rows
        .map(|r| {
            let mut fields = r.split(',');
            let mut next = || fields.next().expect("a field");
            let frame = next().parse().expect("a frame");
            next();
            (frame, next().parse().expect("pixels"))
        })
        .collect();
    let frames: Vec<u64> = rows.iter().map(|r| r.0).collect();
    assert_eq!(frames, (1..=u64::from(run.frames)).collect::<Vec<_>>());
    let mut sorted: Vec<u32> = rows.iter().map(|r| r.1).collect();
    sorted.sort_unstable();
    let median = sorted[sorted.len() / 2];
    let shut = |frame: u64| {
        let lids = values(&lines, "avatar 2", "lids")
            .into_iter()
            .take_while(|v| v.0 <= frame);
        lids.last().is_some_and(|v| v.1.as_f64() >= Some(0.9))
    };
    assert!(frames.iter().any(|&f| shut(f)), "no blink");
    for (frame, pixels) in rows {
        let low = pixels < median / 2;
        assert!(low || !shut(frame), "frame {frame}: {pixels} of {median}, shut");
        let near = (frame.saturating_sub(4)..=frame + 4).any(shut);
        assert!(near || !low, "frame {frame}: {pixels} of {median}, open");
    }
    for (part, named) in [
        (
            "material = \"EyeWite\"",
            "avatar 2 has no material `EyeWite`; there are: ",
        ),
        ("mesh = \"Nose\"", "avatar 2 has no mesh `Nose`; there are: "),
    ] {
        let (run, _, lines, out) = played("curve-unknown", &curve(who, part)).expect("a device");
        assert_eq!(run.frames, 0, "{part}");
        assert!(
            run.failed.len() == 1 && run.failed[0].contains(named),
            "{:?}",
            run.failed
        );
        assert!(!lines.iter().any(|l| l["who"] == "step 1"), "{part}");
        assert!(!out.join("lids.csv").exists(), "{part}");
    }
}

/// The frames of a video in the run folder, or `None` without `ffmpeg`.
fn frames_of(out: &Path, file: &str, pixels: usize) -> Option<usize> {
    let mut ffmpeg = std::process::Command::new("ffmpeg");
    ffmpeg
        .args(["-loglevel", "error", "-threads", "1", "-i"])
        .arg(out.join(file));
    let read = ffmpeg.args(["-f", "rawvideo", "-pix_fmt", "gray", "-"]).output();
    read.ok().map(|r| r.stdout.len() / pixels)
}

#[test]
fn films_do_not_change_the_run() {
    if !device() {
        return;
    }
    let ffmpeg = std::process::Command::new("ffmpeg").arg("-version").output().is_ok();
    let scene = BLINK.replace("{ wait = 7 }", "{ wait = 0.5 }, { picture = \"near\" }, { wait = 0.5 }");
    let films = "sheets = [{ name = \"lids\", camera = \"eyes2\", every = 0.1 }]\n\
                 videos = [{ name = \"walk\" }]\n\
                 curves = [{ name = \"white\", camera = \"eyes2\", who = \"avatar 2\", material = \"EyeWhite\" }]\n";
    let expect = "expect = [{ who = \"avatars\", event = \"blink\", to = 0.1 }]";
    let out = folder("films");
    let scenario = Scenario::read(&format!("{scene}{films}{expect}")).expect("a scenario");
    let run = judged(&scenario, "test", &out, false).expect("set up");
    let (plain, plain_log, ..) = played("films-without", &scene).expect("a device");
    assert!(run.played.failed.is_empty(), "{:?}", run.played.failed);
    assert!(plain.failed.is_empty(), "{:?}", plain.failed);
    let failed: Vec<&str> = run.verdict.failed.iter().map(|f| f.text.as_str()).collect();
    assert!(failed.len() == 1 && failed[0].starts_with("expect 1:"), "{failed:?}");
    let around = run.around.expect("played again");
    for file in ["sheet-lids.png", "walk.mp4", "white.csv"] {
        assert!(!around.join(file).exists(), "{file}");
    }
    let log = std::fs::read_to_string(out.join(LOG)).expect("a log");
    let kept = |log: &str| -> Vec<String> {
        let other = |l: &&str| !l.contains("\"event\":\"picture\"") && !l.contains("\"event\":\"film\"");
        log.lines().filter(other).map(str::to_owned).collect()
    };
    assert_eq!(kept(&log), kept(&plain_log));
    assert_eq!(log.matches("\"event\":\"film\"").count(), 3, "{log}");
    assert!(out.join("sheet-lids.png").is_file());
    assert_eq!(out.join("walk.mp4").is_file(), ffmpeg);
    // Each frame once, though a step's picture is taken in one of them.
    let rows = |out: &Path| -> Vec<u32> {
        let csv = std::fs::read_to_string(out.join("white.csv")).expect("white.csv");
        let rows = csv.lines().skip(1).map(|r| r.split(',').next().expect("a frame"));
        rows.map(|f| f.parse().expect("a number")).collect()
    };
    assert_eq!(rows(&out), (1..=run.played.frames).collect::<Vec<_>>());
    if ffmpeg {
        let found = frames_of(&out, "walk.mp4", 160 * 120);
        assert_eq!(found, Some(run.played.frames as usize));
    }

    // A run that fails in the middle of a step keeps what there was.
    let cut = format!("{scene}limit = 0.4\n{films}");
    let (run, _, _, out) = played("films-cut", &cut).expect("a device");
    assert!(!run.failed.is_empty());
    assert!(out.join("sheet-lids.png").is_file());
    assert_eq!(rows(&out).len(), run.frames as usize);
    if ffmpeg {
        assert_eq!(frames_of(&out, "walk.mp4", 160 * 120), Some(run.frames as usize));
    }
}

#[test]
fn a_users_file_under_a_films_name_stays() {
    if !device() {
        return;
    }
    let text = "avatars = [\"lean\"]\nsize = [64, 64]\nrate = 30\nsteps = [{ wait = 0.1 }]\n\
                videos = [{ name = \"walk\" }]\ncurves = [{ name = \"data\", who = \"avatar 1\" }]\n";
    let base = folder("owned");
    std::fs::create_dir_all(&base).expect("a directory");
    let scenario = base.join("films.toml");
    std::fs::write(&scenario, text).expect("written");
    // A `PATH` without `ffmpeg` needs a process of its own.
    let play = |out: &Path, ffmpeg: bool| {
        let mut client = std::process::Command::new(env!("CARGO_BIN_EXE_civbb-client"));
        client.arg("play").arg(&scenario).arg("--out").arg(out);
        if !ffmpeg {
            client.env("PATH", &base);
        }
        let run = client.output().expect("the client");
        (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned())
    };
    let theirs = |out: &Path, file: &str| std::fs::write(out.join(file), "theirs").expect("written");
    let kept = |out: &Path, file: &str| std::fs::read(out.join(file)).is_ok_and(|b| b == b"theirs");
    for ffmpeg in [true, false] {
        let out = base.join(format!("there-{ffmpeg}"));
        std::fs::create_dir_all(&out).expect("a directory");
        for file in ["walk.mp4", "data.csv"] {
            theirs(&out, file);
        }
        for _ in 0..2 {
            let (passed, said) = play(&out, ffmpeg);
            assert!(!passed && said.contains("walk.mp4 is there"), "{said}");
            assert!(kept(&out, "walk.mp4") && kept(&out, "data.csv"), "{ffmpeg}");
        }
    }
    // A run that wrote no video names none: one put there later is the user's.
    let out = base.join("later");
    let (passed, said) = play(&out, false);
    assert!(passed, "{said}");
    theirs(&out, "walk.mp4");
    for _ in 0..2 {
        let (passed, said) = play(&out, false);
        assert!(!passed && said.contains("walk.mp4 is there"), "{said}");
        assert!(kept(&out, "walk.mp4"));
    }
    // A film renamed in case alone is still the earlier run's where the file system says so.
    if cfg!(windows) {
        std::fs::remove_file(out.join("walk.mp4")).expect("theirs");
        std::fs::write(&scenario, text.replace("\"data\"", "\"Data\"")).expect("written");
        let (passed, said) = play(&out, false);
        assert!(passed, "{said}");
    }
    std::fs::remove_dir_all(base).expect("removed");
}

/// Runs `civbb-client play` in `base`, with `--out` if given: whether it passed and what it said.
fn client(base: &Path, scenario: &Path, out: Option<&Path>) -> (bool, String) {
    let mut client = std::process::Command::new(env!("CARGO_BIN_EXE_civbb-client"));
    client.current_dir(base).arg("play").arg(scenario);
    if let Some(out) = out {
        client.arg("--out").arg(out);
    }
    let run = client.output().expect("the client");
    (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned())
}

/// A scenario file `<test>.toml` of `more` in a folder of its own, and the folder.
fn in_a_folder(test: &str, more: &str) -> (PathBuf, PathBuf) {
    let base = folder(test);
    std::fs::create_dir_all(&base).expect("a directory");
    let scenario = base.join(format!("{test}.toml"));
    let text = "avatars = [\"lean\"]\nsize = [64, 64]\nrate = 30\nsteps = [{ wait = 0.6 }]\npictures = [0.5]\n";
    std::fs::write(&scenario, format!("{text}{more}")).expect("written");
    (base, scenario)
}

#[test]
fn a_users_picture_of_the_same_name_stays() {
    if !device() {
        return;
    }
    let (base, scenario) = in_a_folder("picture", "");
    let out = base.join("out");
    std::fs::create_dir_all(&out).expect("a directory");
    std::fs::write(out.join("15-at.png"), "theirs").expect("written");
    for _ in 0..2 {
        let (passed, said) = client(&base, &scenario, Some(&out));
        assert!(
            !passed && said.contains("15-at.png is there") && said.contains("--out"),
            "{said}"
        );
        assert_eq!(std::fs::read(out.join("15-at.png")).expect("there"), b"theirs");
    }
    std::fs::remove_dir_all(base).expect("removed");
}

#[test]
fn a_refused_run_leaves_the_last_one() {
    if !device() {
        return;
    }
    let (base, scenario) = in_a_folder("refused", "");
    let out = base.join("out");
    let (passed, said) = client(&base, &scenario, Some(&out));
    assert!(passed, "{said}");
    std::fs::create_dir_all(out.join("around")).expect("a directory");
    let named = "{\"format\":1}\n{\"f\":1,\"who\":\"client\",\"event\":\"picture\",\"file\":\"15-at.png\"}\n";
    std::fs::write(out.join("around").join(LOG), named).expect("written");
    std::fs::write(out.join("around/15-at.png"), "earlier").expect("written");
    let files = [LOG, "15-at.png", "around/log.jsonl", "around/15-at.png"];
    let read = || files.map(|f| std::fs::read(out.join(f)).ok());
    let before = read();
    assert!(before.iter().all(Option::is_some), "a file is not there");
    std::fs::write(out.join("walk.mp4"), "theirs").expect("written");
    let (_, again) = in_a_folder("refused", "videos = [{ name = \"walk\" }]\n");
    let (passed, said) = client(&base, &again, Some(&out));
    assert!(!passed && said.contains("walk.mp4 is there"), "{said}");
    assert_eq!(read(), before);
    std::fs::remove_dir_all(base).expect("removed");
}

#[test]
fn a_killed_run_is_cleared_from_the_default_folder() {
    if !device() {
        return;
    }
    let (base, scenario) = in_a_folder("killed", "videos = [{ name = \"walk\" }]\n");
    let out = base.join("target/play/killed");
    // Windows takes `9-AT.png` and `9-at.png` for one file.
    let mut left = vec!["walk.mp4", "15-at.png", "around/15-at.png"];
    left.extend(cfg!(windows).then_some("9-AT.png"));
    let leave = || {
        std::fs::create_dir_all(out.join("around")).expect("a directory");
        for file in left.iter().chain(&["2024-party.png"]) {
            std::fs::write(out.join(file), "theirs").expect("written");
        }
    };
    let kept = |file: &str| std::fs::read(out.join(file)).is_ok_and(|b| b == b"theirs");
    leave();
    let (passed, said) = client(&base, &scenario, None);
    assert!(passed, "{said}");
    assert!(kept("2024-party.png") && !left.iter().any(|f| kept(f)));
    // The same folder, named by the user.
    std::fs::remove_file(out.join(LOG)).expect("a log");
    leave();
    let (passed, said) = client(&base, &scenario, Some(&out));
    assert!(!passed && said.contains("is there"), "{said}");
    assert!(left.iter().all(|f| kept(f)));
    std::fs::remove_dir_all(base).expect("removed");
}
