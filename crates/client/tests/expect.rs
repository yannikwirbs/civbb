//! Expectations of scenarios (ADR 0316): reading them, and judging logs and pictures written here.

use std::path::{Path, PathBuf};

use civbb_client::play::expect::{Verdict, judge};
use civbb_client::play::log::{Header, Log};
use civbb_client::play::scenario::Scenario;
use image::{Rgba, RgbaImage};
use serde_json::Value;

/// Frames a second of the logs here.
const RATE: u32 = 10;

fn scenario(expect: &str, steps: &str) -> Result<Scenario, String> {
    let text = format!("avatars = [\"eyes\", \"eyes\"]\nrate = {RATE}\nsteps = [{steps}]\nexpect = [{expect}]");
    Scenario::read(&text)
}

/// A log with what `write` puts into it.
fn log(write: impl FnOnce(&mut Log<Vec<u8>>)) -> String {
    let mut log = Log::new(Vec::new());
    log.begin(&Header {
        scenario: "s".into(),
        rate: RATE,
        seed: 0,
        avatars: vec!["eyes".into(), "eyes".into()],
    });
    write(&mut log);
    String::from_utf8(log.finish().expect("written")).expect("UTF-8")
}

fn judged(expect: &str, steps: &str, log: &str, frames: u32, folder: Option<&Path>) -> Verdict {
    let scenario = scenario(expect, steps).expect("readable");
    judge(&scenario.expect, log, frames, RATE, folder).expect("judged")
}

/// The failures' texts of expectations without marks, judged over `frames` frames.
fn failures(expect: &str, log: &str, frames: u32) -> Vec<String> {
    let verdict = judged(expect, "", log, frames, None);
    verdict.failed.into_iter().map(|f| f.text).collect()
}

fn holds(expect: &str, log: &str, frames: u32) {
    assert_eq!(failures(expect, log, frames), Vec::<String>::new(), "{expect}");
}

/// The one failure has all of `words`.
fn fails(expect: &str, log: &str, frames: u32, words: &[&str]) {
    let failed = failures(expect, log, frames);
    assert_eq!(failed.len(), 1, "{expect}: {failed:?}");
    for word in words {
        assert!(failed[0].contains(word), "{expect}: {} lacks {word}", failed[0]);
    }
}

#[test]
fn expectations_are_read() {
    let examples = r#"
        { name = "everybody blinks", who = "avatars", event = "blink" },
        { who = "avatars", event = "blink", apart = 0.1 },
        { who = "avatar 2", key = "looks_at", at = "left", is = "avatar 1" },
        { who = "player", key = "at", part = 1, from = "seated", to = 20, least = 0.2, most = 0.5 },
        { who = "avatar 1", key = "lids", least = 0.9, holds = "once" },
        { pictures = ["standing", "crouched"], changes = 0.03, area = [100, 0, 200, 180] },
        { picture = "dark", most = 0.2, known = 110 },
    "#;
    let steps = r#"{ mark = "left" }, { wait = 1 }, { mark = "seated" }"#;
    let read = scenario(examples, steps).expect("the ADR's examples");
    assert_eq!(read.expect.len(), 7);
    assert_eq!(read.steps[0].to_string(), "mark left");

    let wrong = |expect: &str, word: &str| {
        let good = r#"{ who = "player", key = "at", stays = 1 }"#;
        let error = scenario(&format!("{good}, {expect}"), steps).expect_err(expect);
        assert!(error.starts_with("expect 2: "), "{expect}: {error}");
        assert!(error.contains(word), "{expect}: {error} lacks {word}");
    };
    wrong(r#"{ who = "player", key = "at", stays = 1, size = 2 }"#, "size");
    wrong(r#"{ who = "player", key = "at", event = "blink" }"#, "exactly one");
    wrong(r#"{ who = "avatar 3", event = "blink" }"#, "no avatar 3, only 1 to 2");
    wrong(r#"{ who = "avatars", event = "blonk" }"#, "no event is called `blonk`");
    wrong(
        r#"{ who = "player", key = "at", stays = 1, from = "right" }"#,
        "mark `right`",
    );
    wrong(
        r#"{ who = "player", key = "at", stays = 1, from = 3, to = 2 }"#,
        "`from` is after `to`",
    );
    wrong(r#"{ who = "player", key = "at", stays = 1, within = 1 }"#, "`within`");
    wrong(
        r#"{ who = "avatars", key = "lids", event = "blink", apart = 1 }"#,
        "exactly one",
    );
    wrong(r#"{ who = "avatar 1", key = "lids", stays = 1, apart = 1 }"#, "`apart`");
    wrong(r#"{ who = "player", key = "at", is = nan }"#, "finite");
    wrong(r#"{ who = "player", key = "at", least = nan }"#, "finite");
    wrong(r#"{ who = "player", key = "at" }"#, "needs `is`");
    wrong(r#"{ key = "at", stays = 1 }"#, "`who`");
    wrong(r#"{ picture = "a", most = 1, who = "player" }"#, "`who`");
    wrong(r#"{ pictures = ["a", "b"] }"#, "`changes` or `stays`");

    wrong(r#"{ diff = "blink", least = 1 }"#, "there are: none");
    wrong(r#"{ who = "player", key = "at", stays = 1, mesh = "Body" }"#, "`mesh`");
    wrong(r#"{ picture = "a", most = 1, material = "Body" }"#, "`material`");

    let diffs = "diffs = [{ name = \"a\", between = [0, 1] }, { name = \"b\", between = [1, 2] }]";
    let read = |expect: &str| {
        let text = format!("avatars = [\"eyes\", \"eyes\"]\n{diffs}\nexpect = [{expect}]");
        Scenario::read(&text)
    };
    let good = r#"{ diff = "a", least = 0.1 }, { diff = "b", who = "world", most = 1 },
        { diff = "a", who = "avatars", mesh = "Body", least = 0 },
        { diff = "a", who = "avatar 2", material = "EyeWhite", least = 0.5, known = 1 }"#;
    assert_eq!(read(good).expect("readable").expect.len(), 4);
    for (expect, word) in [
        (r#"{ diff = "c", least = 1 }"#, "there are: a, b"),
        (r#"{ diff = "a" }"#, "`least` or `most`"),
        (r#"{ diff = "a", is = 1 }"#, "`is`"),
        (r#"{ diff = "a", least = 1, within = 1 }"#, "`within`"),
        (r#"{ diff = "a", least = 1, area = [0, 0, 1, 1] }"#, "`area`"),
        (r#"{ diff = "a", least = 1, at = 1 }"#, "`at`"),
        (r#"{ diff = "a", least = 1, from = 1 }"#, "`from`"),
        (r#"{ diff = "a", least = 1, changes = 1 }"#, "`changes`"),
        (r#"{ diff = "a", least = 1, who = "player" }"#, "`who`"),
        (r#"{ diff = "a", least = 1, who = "avatar 3" }"#, "`who`"),
        (r#"{ diff = "a", least = 1, picture = "a" }"#, "exactly one"),
        (r#"{ diff = "a", least = nan }"#, "finite"),
    ] {
        let error = read(expect).expect_err(expect);
        assert!(
            error.starts_with("expect 1: ") && error.contains(word),
            "{expect}: {error}"
        );
    }

    let twice = scenario("", r#"{ mark = "a" }, { mark = "a" }"#).expect_err("two marks");
    assert!(twice.contains("step 2") && twice.contains("`a`"), "{twice}");
}

#[test]
fn a_value_is_judged_over_its_span() {
    // `x` is written at 0 s only, `y` is 0, 5 from frame 7 for one frame, and 9 after 2 s.
    let log = log(|log| {
        log.at(0, RATE);
        log.value("player", "x", 1.0, 0.0);
        log.value("player", "y", 0.0, 0.0);
        log.at(7, RATE);
        log.value("player", "y", 3.0, 0.0);
        // The last line of a frame counts.
        log.value("player", "y", 5.0, 0.0);
        log.at(8, RATE);
        log.value("player", "y", 0.0, 0.0);
        log.at(21, RATE);
        log.value("player", "y", 9.0, 0.0);
    });
    let y = |rest: &str| format!(r#"{{ who = "player", key = "y", {rest} }}"#);
    holds(r#"{ who = "player", key = "x", is = 1, from = 5, to = 6 }"#, &log, 60);
    // Always: a line after the span doesn't count, one in its last frame does.
    holds(&y("is = 0, from = 1, to = 2"), &log, 30);
    fails(
        &y("is = 0, from = 1, to = 2.1"),
        &log,
        30,
        &["found 9.0 at 2.1 s", "1 s to 2.1 s"],
    );
    let once_wrong = judged(&y("is = 0, to = 2"), "", &log, 30, None).failed;
    assert_eq!(once_wrong.len(), 1);
    assert_eq!(once_wrong[0].times, [0.7]);
    assert_eq!(
        once_wrong[0].text,
        "expect 1: player y: expected 0 0 s to 2 s, found 5.0 at 0.7 s"
    );
    // Once.
    holds(&y(r#"least = 5, holds = "once""#), &log, 30);
    fails(
        &y(r#"least = 10, holds = "once""#),
        &log,
        30,
        &["at least 10 once", "found only 0..9"],
    );
    // Never.
    holds(&y(r#"is = 3, holds = "never""#), &log, 30);
    fails(
        &y(r#"most = 1, least = -1, holds = "never""#),
        &log,
        30,
        &["never", "found 0.0 at 0 s"],
    );
    fails(
        &y(r#"is = 5, within = 0.5, holds = "never""#),
        &log,
        30,
        &["5 within 0.5", "at 0.7 s"],
    );
    // One moment, and after the run.
    fails(&y("is = 0, at = 0.7"), &log, 30, &["at 0.7 s, found 5.0"]);
    fails(&y("is = 0, at = 9"), &log, 30, &["the run ended at 3 s"]);
}

#[test]
fn changes_and_stays() {
    let log = log(|log| {
        log.at(0, RATE);
        log.value("player", "n", 1.0, 0.0);
        log.value("player", "l", &[0.0, 1.0][..], 0.0);
        log.value("player", "word", "a", 0.0);
        log.value("player", "yaw", -179.0, 0.0);
        log.at(10, RATE);
        log.value("player", "n", 1.5, 0.0);
        log.value("player", "l", &[0.0, 3.0][..], 0.0);
        log.value("player", "word", "b", 0.0);
        log.value("player", "yaw", 180.0, 0.0);
    });
    let key = |key: &str, rest: &str| format!(r#"{{ who = "player", key = "{key}", {rest} }}"#);
    holds(&key("n", "changes = 0.4"), &log, 20);
    holds(&key("n", "stays = 0.5"), &log, 20);
    fails(&key("n", "changes = 0.5"), &log, 20, &["more than 0.5", "1..1.5"]);
    fails(
        &key("n", "stays = 0.4"),
        &log,
        20,
        &["within 0.4 of 1.0", "found 1.5 at 1 s"],
    );
    holds(&key("l", "changes = 1.9"), &log, 20);
    fails(&key("l", "stays = 1.9"), &log, 20, &["[0.0,3.0]"]);
    holds(&key("l", "part = 0, stays = 0"), &log, 20);
    holds(&key("l", "part = 1, changes = 1.9"), &log, 20);
    fails(&key("l", "part = 2, stays = 1"), &log, 20, &["no part 2"]);
    holds(&key("word", "changes = 1000"), &log, 20);
    fails(&key("word", "stays = 1000"), &log, 20, &[r#"found "b""#]);
    // -179 to 180 is one degree.
    holds(&key("yaw", "stays = 1"), &log, 20);
    fails(&key("yaw", "changes = 1"), &log, 20, &["more than 1"]);
    holds(&key("yaw", "is = -180, at = 1"), &log, 20);
}

#[test]
fn events_are_counted() {
    let log = log(|log| {
        for frame in [5, 20, 40] {
            log.at(frame, RATE);
            log.event("avatar 1", "blink", &[]);
        }
        log.at(40, RATE);
        log.event("avatar 2", "blink", &[]);
    });
    let blink = |rest: &str| format!(r#"{{ who = "avatar 1", event = "blink"{rest} }}"#);
    holds(&blink(""), &log, 50);
    holds(&blink(", is = 1, from = 1, to = 3"), &log, 50);
    holds(&blink(", least = 2, most = 3"), &log, 50);
    fails(
        &blink(", least = 4"),
        &log,
        50,
        &["at least 4 blink, found 3 by avatar 1"],
    );
    let surplus = judged(&blink(", most = 0"), "", &log, 50, None).failed;
    assert_eq!(surplus[0].times, [0.5]);
    holds(&blink(", most = 0, from = 2.1, to = 3.9"), &log, 50);
    // Without a condition it has to come once.
    let none = judged(&blink(", from = 4.1"), "", &log, 50, None).failed;
    assert_eq!(
        none[0].text,
        "expect 1: expected at least 1 blink, found none by avatar 1, 4.1 s to 5 s"
    );
    assert_eq!(none[0].times, [4.1, 4.5, 5.0]);
    fails(
        r#"{ name = "all", who = "avatars", event = "blink", from = 4.1 }"#,
        &log,
        50,
        &["expect 1 (all)", "found none by anybody"],
    );
    let all = |rest: &str| format!(r#"{{ who = "avatars", event = "blink", {rest} }}"#);
    holds(&all("apart = 0.1"), &log, 50);
    holds(&all("apart = 3.5"), &log, 50);
    fails(&all("apart = 3.6"), &log, 50, &["at least 3.6 s apart, found 3.5 s"]);
    fails(&all("apart = 0.1, from = 4"), &log, 50, &["found 0 s"]);
    fails(&all("apart = 0.1, to = 3"), &log, 50, &["found none by avatar 2"]);
}

#[test]
fn what_is_not_in_the_log_fails() {
    let log = log(|log| {
        log.at(0, RATE);
        log.value("avatar 2", "eyes", "own", 0.0);
        log.value("avatar 2", "looks_at", None::<&str>, 0.0);
    });
    let key = |rest: &str| format!(r#"{{ who = "avatar 2", {rest} }}"#);
    fails(
        &key(r#"key = "lidz", least = 0"#),
        &log,
        10,
        &["no key `lidz`", "eyes, looks_at"],
    );
    fails(
        &key(r#"key = "lidz", least = 0, known = 7"#),
        &log,
        10,
        &["no key `lidz`"],
    );
    fails(&key(r#"key = "looks_at", is = "avatar 1""#), &log, 10, &["found null"]);
    fails(&key(r#"key = "looks_at", least = 0"#), &log, 10, &["found null"]);
    fails(&key(r#"key = "looks_at", stays = 1"#), &log, 10, &["found null"]);
    fails(&key(r#"key = "looks_at", changes = 1"#), &log, 10, &["found null"]);
    holds(&key(r#"key = "looks_at", is = "avatar 1", holds = "never""#), &log, 10);
    let both = r#"{ who = "avatars", key = "eyes", is = "own" }"#;
    fails(both, &log, 10, &["avatar 1 has no key `eyes`; its keys: none"]);
    // A value that comes only later is not found either, and no open issue excuses that.
    let late = self::log(|log| {
        log.at(0, RATE);
        log.at(20, RATE);
        log.value("player", "x", 1.0, 0.0);
    });
    let early = r#"{ who = "player", key = "x", is = 1, at = 0.3 }"#;
    fails(early, &late, 30, &["found none yet"]);
    let known = r#"{ who = "player", key = "x", is = 1, at = 0.3, known = 7 }"#;
    let verdict = judged(known, "", &late, 30, None);
    assert_eq!(verdict.failed.len(), 1, "{verdict:?}");
    assert!(verdict.failed[0].text.contains("found none yet"), "{verdict:?}");
    assert!(verdict.known.is_empty(), "{verdict:?}");
    // A mark the run never got to.
    let marked = judged(
        &key(r#"key = "eyes", is = "own", at = "m""#),
        r#"{ mark = "m" }"#,
        &log,
        10,
        None,
    );
    assert!(
        marked.failed[0].text.contains("never got to the mark `m`"),
        "{marked:?}"
    );
}

#[test]
fn a_known_bug_has_to_fail() {
    let log = log(|log| {
        log.at(0, RATE);
        log.value("player", "x", 1.0, 0.0);
    });
    let still = judged(
        r#"{ who = "player", key = "x", is = 2, known = 367 }"#,
        "",
        &log,
        10,
        None,
    );
    assert_eq!(still.failed, []);
    assert_eq!(
        still.known,
        ["known #367: expect 1: player x: expected 2 0 s to 1 s, found 1.0 at 0 s"]
    );
    let fixed = judged(
        r#"{ who = "player", key = "x", is = 1, known = 367 }"#,
        "",
        &log,
        10,
        None,
    );
    assert_eq!(fixed.known, Vec::<String>::new());
    assert_eq!(fixed.failed[0].text, "expect 1: #367 seems fixed: take `known` out");
}

/// A folder with these pictures, and a log that says so.
fn pictures(test: &str, pictures: &[(&str, RgbaImage)]) -> (PathBuf, String) {
    let folder = std::env::temp_dir().join(format!("civbb-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let log = log(|log| {
        for (frame, (name, picture)) in pictures.iter().enumerate() {
            let file = format!("{}-{name}.png", frame + 1);
            picture.save(folder.join(&file)).expect("a picture");
            log.at(frame as u32 + 1, RATE);
            log.event("client", "picture", &[("file", Value::from(file))]);
        }
    });
    (folder, log)
}

#[test]
fn pictures_are_compared() {
    let flat = |v: u8| RgbaImage::from_pixel(8, 8, Rgba([v, v, v, 255]));
    let mut quarter = flat(0);
    for x in 0..4 {
        for y in 0..4 {
            quarter.put_pixel(x, y, Rgba([0, 9, 0, 255]));
        }
    }
    let (folder, log) = pictures(
        "expect",
        &[
            ("black", flat(0)),
            ("near", flat(8)),
            ("quarter", quarter),
            ("white", flat(255)),
            ("half", flat(128)),
            ("small", RgbaImage::new(4, 4)),
            ("twice", flat(0)),
            ("twice", flat(0)),
        ],
    );
    let failed = |expect: &str| {
        let verdict = judged(expect, "", &log, 10, Some(&folder));
        verdict.failed.into_iter().map(|f| f.text).collect::<Vec<_>>()
    };
    let holds = |expect: &str| assert_eq!(failed(expect), Vec::<String>::new(), "{expect}");
    let fails = |expect: &str, word: &str| {
        let failed = failed(expect);
        assert_eq!(failed.len(), 1, "{expect}: {failed:?}");
        assert!(failed[0].contains(word), "{expect}: {} lacks {word}", failed[0]);
    };
    holds(r#"{ pictures = ["black", "near"], stays = 0 }"#);
    fails(
        r#"{ pictures = ["black", "near"], changes = 0 }"#,
        "more than 0 of the pixels to differ, found 0.0000",
    );
    holds(r#"{ pictures = ["black", "quarter"], changes = 0.24, stays = 0.25 }"#);
    fails(r#"{ pictures = ["black", "quarter"], stays = 0.24 }"#, "found 0.2500");
    holds(r#"{ pictures = ["black", "quarter"], changes = 0.99, area = [0, 0, 4, 4] }"#);
    holds(r#"{ pictures = ["black", "quarter"], stays = 0, area = [4, 0, 4, 8] }"#);
    holds(r#"{ picture = "black", is = 0 }"#);
    holds(r#"{ picture = "white", is = 1, within = 0.001 }"#);
    holds(r#"{ picture = "half", least = 0.5, most = 0.51 }"#);
    fails(
        r#"{ picture = "half", most = 0.2 }"#,
        "brightness of `half`: expected at most 0.2, found 0.5020",
    );
    fails(r#"{ pictures = ["black", "small"], stays = 0 }"#, "8 by 8 and 4 by 4");
    fails(
        r#"{ picture = "black", most = 1, area = [4, 4, 5, 1] }"#,
        "not inside a picture of 8 by 8",
    );
    fails(r#"{ picture = "none", most = 1 }"#, "there are: black, near, quarter");
    fails(r#"{ picture = "none", most = 1, known = 3 }"#, "no picture `none`");
    fails(r#"{ picture = "twice", most = 1 }"#, "2 pictures are called `twice`");
    let window = judged(r#"{ picture = "black", most = 1 }"#, "", &log, 10, None);
    assert_eq!((window.unchecked, window.failed.len()), (1, 0));
    std::fs::remove_dir_all(&folder).expect("removed");
}

#[test]
fn a_difference_is_judged() {
    let folder = std::env::temp_dir().join(format!("civbb-diff-expect-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let part = |who: &str, mesh: &str, material: &str, pixels: u32, changed: u32| {
        format!(
            r#"{{"who":"{who}","mesh":"{mesh}","material":"{material}","pixels":{pixels},"changed":{changed},"share":0}}"#
        )
    };
    let parts = [
        part("avatar 2", "Body", "EyeWhite", 100, 100),
        part("avatar 2", "Body", "Skin", 900, 0),
        part("world", "Floor", "Stone", 200, 50),
    ];
    let line = format!(
        r#"{{"diff":"blink","from":15,"to":30,"camera":null,"share":0.0312,"box":[0,0,1,1],"parts":[{}]}}"#,
        parts.join(",")
    );
    std::fs::write(folder.join("diffs.jsonl"), format!("{line}\n")).expect("written");
    let log = log(|_| {});
    let diffs = "diffs = [{ name = \"blink\", between = [0.5, 1] }, { name = \"other\", between = [1, 2] }]";
    let verdict = |expect: &str, folder: Option<&Path>| {
        let text = format!("avatars = [\"eyes\", \"eyes\"]\n{diffs}\nexpect = [{expect}]");
        let scenario = Scenario::read(&text).expect("readable");
        judge(&scenario.expect, &log, 60, RATE, folder).expect("judged")
    };
    let failed = |expect: &str| verdict(expect, Some(&folder)).failed;
    let holds = |expect: &str| assert!(failed(expect).is_empty(), "{expect}: {:?}", failed(expect));
    let fails = |expect: &str, word: &str| {
        let failed = failed(expect);
        assert_eq!(failed.len(), 1, "{expect}: {failed:?}");
        let text = &failed[0].text;
        assert!(text.contains(word), "{expect}: {text} lacks {word}");
    };
    holds(r#"{ diff = "blink", least = 0.0312, most = 0.0312 }"#);
    fails(
        r#"{ name = "it blinks", diff = "blink", least = 0.5 }"#,
        "expect 1 (it blinks): `blink`: expected at least 0.5 of the picture to change, found 0.0312",
    );
    holds(r#"{ diff = "blink", who = "avatar 2", material = "EyeWhite", least = 1 }"#);
    holds(r#"{ diff = "blink", material = "Skin", most = 0 }"#);
    // Both parts of the mesh together.
    holds(r#"{ diff = "blink", mesh = "Body", least = 0.1, most = 0.1 }"#);
    holds(r#"{ diff = "blink", who = "avatars", least = 0.1, most = 0.1 }"#);
    holds(r#"{ diff = "blink", who = "world", least = 0.25, most = 0.25 }"#);
    fails(
        r#"{ diff = "blink", who = "avatar 2", material = "EyeWhite", most = 0.5 }"#,
        "expected at most 0.5 of avatar 2 EyeWhite to change, found 1.0000",
    );
    let wrong = failed(r#"{ diff = "blink", most = 0 }"#);
    let seconds = [15, 30].map(|f| f64::from(f) / f64::from(RATE));
    assert_eq!(wrong[0].times, seconds);
    let known = verdict(r#"{ diff = "blink", most = 0, known = 3 }"#, Some(&folder));
    assert_eq!((known.failed.len(), known.known.len()), (0, 1));
    fails(
        r#"{ diff = "blink", who = "avatar 2", material = "EyeWite", least = 0 }"#,
        "`blink` shows no avatar 2 EyeWite; there are: avatar 2 Body EyeWhite",
    );
    fails(
        r#"{ diff = "blink", who = "avatar 1", least = 0, known = 3 }"#,
        "shows no avatar 1",
    );
    fails(r#"{ diff = "other", least = 0, known = 3 }"#, "no difference `other`");
    let window = verdict(r#"{ diff = "blink", least = 1 }"#, None);
    assert_eq!((window.unchecked, window.failed.len()), (1, 0));
    std::fs::remove_dir_all(&folder).expect("removed");
}
