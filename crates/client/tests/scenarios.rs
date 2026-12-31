//! Scenarios played through the assembled viewer (`play::run`, ADR 0312). Skips without a graphics device.

use std::path::PathBuf;

use civbb_client::play::run::{LOG, Played, play};
use civbb_client::play::scenario::Scenario;
use serde_json::Value;

/// Plays `text` into a folder of its own; `None` without a device.
fn played(test: &str, text: &str) -> Option<(Played, String, Vec<Value>, PathBuf)> {
    match civbb_render::Renderer::headless(false, 64, 64) {
        Ok(_) => {}
        Err(e @ (civbb_render::Error::Load(_) | civbb_render::Error::NoDevice)) => {
            eprintln!("skipped: {e}");
            return None;
        }
        Err(e) => panic!("{e}"),
    }
    let scenario = Scenario::read(text).expect("a scenario");
    let out = std::env::temp_dir().join(format!("civbb-play-{test}-{}", std::process::id()));
    let played = play(&scenario, "test", &out, false).expect("set up");
    let log = std::fs::read_to_string(out.join(LOG)).expect("a log");
    let lines = log.lines().map(|l| serde_json::from_str(l).expect("a JSON line"));
    let lines = lines.collect();
    Some((played, log, lines, out))
}

/// The values of `who`'s `key`, each with its frame.
fn values<'a>(lines: &'a [Value], who: &str, key: &str) -> Vec<(u64, &'a Value)> {
    let of = lines.iter().filter(|l| l["who"] == who && l["key"] == key);
    of.map(|l| (l["f"].as_u64().expect("a frame"), &l["value"])).collect()
}

/// The frame in which `step n` was done.
fn done(lines: &[Value], n: u32) -> u64 {
    let who = format!("step {n}");
    let line = lines.iter().find(|l| l["who"] == who.as_str() && l["event"] == "done");
    line.and_then(|l| l["f"].as_u64())
        .unwrap_or_else(|| panic!("{who} is not done"))
}

/// The value that held in `frame`.
fn held<'a>(lines: &'a [Value], who: &str, key: &str, frame: u64) -> &'a Value {
    let before = values(lines, who, key).into_iter().take_while(|v| v.0 <= frame);
    before.last().expect("a value").1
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
  { walk = { by = [0, 1], for = 1 } },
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
    assert_eq!(open, [0.0, 1.0, 0.0]);
    done(&first.2, 8);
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
    fails(
        "limit",
        "limit = 1\nsteps = [{ wait = 100 }]",
        &["step 1 (wait 100)", "limit of 1 s"],
    );
    let real = "real_limit = 0.001\nsteps = [{ wait = 100 }]";
    fails("real", real, &["step 1 (wait 100)", "wall time"]);
}

/// #178.
#[test]
fn the_eyes_blink_and_follow() {
    let Some((run, _, lines, _)) = played("eyes", include_str!("../scenarios/eyes.toml")) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let first = [1, 2, 3, 4].map(|n| {
        let who = format!("avatar {n}");
        let blink = lines.iter().find(|l| l["who"] == who.as_str() && l["event"] == "blink");
        blink.unwrap_or_else(|| panic!("{who} never blinked"))["f"].as_u64()
    });
    assert!(
        first.iter().any(|f| *f != first[0]),
        "all avatars blinked first in frame {first:?}"
    );
    for (end, side) in [("-left.png", 1.0), ("-right.png", -1.0)] {
        let picture = lines
            .iter()
            .find(|l| l["event"] == "picture" && l["file"].as_str().is_some_and(|f| f.ends_with(end)));
        let frame = picture.and_then(|l| l["f"].as_u64()).expect("a picture");
        let at = held(&lines, "avatar 2", "looks_at", frame);
        assert_eq!(at, "avatar 1", "avatar 2 looks at {at} at {end}");
        let look = held(&lines, "avatar 2", "look", frame);
        let yaw = look[0].as_f64().unwrap_or_default();
        assert!(yaw * side > 5.0, "avatar 2 looks to {look} at {end}");
    }
}
