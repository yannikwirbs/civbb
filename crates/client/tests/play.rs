//! Scripted scenarios (ADR 0312): the scenario file, the log, what a runtime puts into it and the questions to it.

use std::sync::Arc;

use civbb_client::frame::{Fixed, Runtime, Shows};
use civbb_client::package::{Handle, Package};
use civbb_client::play::log::{Header, Log};
use civbb_client::play::query::query;
use civbb_client::play::scenario::{Action, Button, Goal, Heading, Mouse, Scenario, Step, Turn, Walk};
use civbb_client::play::watch::Watch;
use civbb_client::player::{Player, View};
use civbb_core::math::Pose;
use civbb_format::state::{Entry, EntryKind};
use serde_json::Value;
use winit::keyboard::KeyCode;

use crate::scripts::{module, scripts, until, world_of};

const RATE: u32 = 30;

#[test]
fn a_scenario_is_read() {
    let s = Scenario::read(
        r#"
        avatars = ["eyes"]
        copies = 4
        world = "test"
        size = [640, 360]
        rate = 60
        seed = 1
        limit = 60
        pictures = [14.0]
        steps = [
            { wait = 14 },
            { walk = { before = 2, away = 1.5 } },
            { turn = { towards = 2 } },
            { picture = "near" },
            "jump",
        ]
        "#,
    )
    .expect("the ADR's example");
    assert_eq!(s.avatars, ["eyes"]);
    assert_eq!((s.copies, s.world.as_deref(), s.size), (4, Some("test"), [640, 360]));
    assert_eq!((s.rate, s.seed, s.limit, s.pictures), (60, 1, 60.0, vec![14.0]));
    let walk = Walk {
        goal: Goal::Before {
            avatar: 2,
            away: 1.5,
            aside: 0.0,
        },
        run: false,
    };
    let turn = Turn {
        heading: Some(Heading::Towards(2)),
        up: None,
    };
    assert_eq!(
        s.steps,
        [
            Step::Wait(14.0),
            Step::Walk(walk),
            Step::Turn(turn),
            Step::Picture("near".into()),
            Step::Jump
        ]
    );
    let text: Vec<String> = s.steps.iter().map(Step::to_string).collect();
    assert_eq!(
        text,
        [
            "wait 14",
            "walk before 2, away 1.5",
            "turn towards 2",
            "picture near",
            "jump"
        ]
    );

    let s = Scenario::read(r#"avatars = ["lean"]"#).expect("almost empty");
    assert_eq!((s.copies, s.world, s.key, s.size), (1, None, None, [640, 360]));
    assert_eq!((s.rate, s.seed, s.limit, s.real_limit), (60, 0, 60.0, 300.0));
    assert_eq!((s.view, s.pictures.len(), s.steps.len()), (View::Orbit, 0, 0));

    let s = Scenario::read(
        r#"
        avatars = ["a.civpkg"]
        key = "key"
        view = "third"
        steps = ["floor_pose", "sit", { key = { hold = "KeyW" } }, { mouse = { press = "right" } },
            { gesture = { left = 1, right = 7 } }, { walk = { by = [0, 1], for = 2, run = true } },
            { turn = { up = -10 } }, { view = "first" }, { focus = false }]
        "#,
    )
    .expect("every other shape");
    assert_eq!(s.view, View::Third);
    assert_eq!(s.steps[2], Step::Key(Action::Hold, KeyCode::KeyW));
    assert_eq!(s.steps[3], Step::Mouse(Mouse::Button(Action::Press, Button::Right)));
    let text: Vec<String> = s.steps.iter().map(Step::to_string).collect();
    assert_eq!(
        text,
        [
            "floor_pose",
            "sit",
            "key hold KeyW",
            "mouse press right",
            "gesture left 1, right 7",
            "walk by [0, 1], for 2, run",
            "turn up -10",
            "view first",
            "focus false"
        ]
    );
}

#[test]
fn what_is_wrong_with_a_scenario_is_said() {
    let wrong = |rest: &str, named: &str| {
        let text = format!("avatars = [\"lean\", \"eyes\"]\n{rest}");
        let error = Scenario::read(&text).expect_err(rest);
        assert!(error.contains(named), "{rest}: {error}");
    };
    wrong("colour = 1", "colour");
    wrong(r#"steps = ["jump", "dance"]"#, "step 2");
    wrong(r#"steps = [{ wait = 1, focus = true }]"#, "step 1");
    wrong("copies = 0", "copies");
    wrong("copies = 51", "copies");
    wrong("rate = 0", "rate");
    wrong("size = [8, 8]", "size");
    wrong("limit = nan", "limit");
    wrong("pictures = [nan]", "pictures");
    wrong("steps = [{ walk = { to = [0, 1], before = 1, away = 1 } }]", "step 1");
    wrong("steps = [{ walk = { before = 3, away = 1 } }]", "avatar 3");
    wrong("steps = [{ turn = { towards = 0 } }]", "avatar 0");
    wrong("steps = [{ wait = nan }]", "step 1: `wait`");
    wrong("steps = [{ walk = { to = [0, 1], speed = 2 } }]", "speed");
    wrong(r#"steps = [{ picture = "a/b" }]"#, "step 1");
    wrong(r#"steps = [{ key = { press = "Meta" } }]"#, "Meta");
    wrong("steps = [{ walk = { by = [0, 2], for = 1 } }]", "`by`");
    wrong("steps = [{ turn = { up = 90 } }]", "`up`");
    let error = Scenario::read(r#"avatars = ["a.civpkg"]"#).expect_err("no key");
    assert!(error.contains("`key`"), "{error}");
    let error = Scenario::read(r#"avatars = ["leen"]"#).expect_err("no such avatar");
    assert!(error.contains("leen"), "{error}");
}

fn text(log: Log<Vec<u8>>) -> String {
    String::from_utf8(log.finish().expect("written")).expect("UTF-8")
}

#[test]
fn a_value_is_written_when_it_changes() {
    let mut log = Log::new(Vec::new());
    let series = [0.0, 0.015, 0.019, 0.025, 0.03, 0.04, 0.051, 0.001, -0.0];
    for (frame, v) in series.into_iter().enumerate() {
        log.at(frame as u32, RATE);
        log.value("player", "x", v, 0.02);
    }
    log.value("player", "word", "a", 0.0);
    log.value("player", "word", "a", 0.0);
    log.value("player", "word", None::<&str>, 0.0);
    log.value("player", "list", &[1.0, 2.0][..], 1.0);
    log.value("player", "list", &[1.5, 2.5][..], 1.0);
    log.value("player", "list", &[1.0, 3.5][..], 1.0);
    log.value("player", "odd", f32::NAN, 0.1);
    log.value("player", "odd", f32::NAN, 0.1);
    log.event("player", "blink", &[("z", 1.into()), ("a", "b".into())]);
    let text = text(log);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines,
        [
            r#"{"f":0,"t":0.0,"who":"player","key":"x","value":0.0}"#,
            r#"{"f":3,"t":0.1,"who":"player","key":"x","value":0.03}"#,
            r#"{"f":6,"t":0.2,"who":"player","key":"x","value":0.05}"#,
            r#"{"f":7,"t":0.2333,"who":"player","key":"x","value":0.0}"#,
            r#"{"f":8,"t":0.2667,"who":"player","key":"word","value":"a"}"#,
            r#"{"f":8,"t":0.2667,"who":"player","key":"word","value":null}"#,
            r#"{"f":8,"t":0.2667,"who":"player","key":"list","value":[1.0,2.0]}"#,
            r#"{"f":8,"t":0.2667,"who":"player","key":"list","value":[1.0,4.0]}"#,
            r#"{"f":8,"t":0.2667,"who":"player","key":"odd","value":"nan"}"#,
            r#"{"f":8,"t":0.2667,"who":"player","event":"blink","z":1,"a":"b"}"#,
        ]
    );
}

fn package(avatar: civbb_format::Document) -> Handle {
    Package::new(avatar, Vec::new())
}

/// The lines of `who` with `name` as key or event.
fn of<'a>(lines: &'a [Value], who: &'a str, name: &'a str) -> impl Iterator<Item = &'a Value> {
    let named = move |l: &&Value| l["who"] == who && (l["key"] == name || l["event"] == name);
    lines.iter().filter(named)
}

fn parsed(log: &str) -> Vec<Value> {
    let lines = log.lines().map(|l| serde_json::from_str(l).expect("a JSON line"));
    lines.collect()
}

/// Two avatars with eyes, face to face, the player on the first: 10 s, then the second behind the first for 3 s.
fn eyes_run() -> String {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::lean());
    civbb_corpus::eyes::add(&mut avatar, true);
    let package = package(avatar);
    let mut runtime = Runtime::default();
    runtime.add_player();
    runtime.add_eyes();
    let first = runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    let mut there = Pose {
        pos: [0.0, 0.0, 1.5],
        rot: [0.0, 1.0, 0.0, 0.0],
        scale: 1.0,
    };
    let second = runtime.spawn(civbb_client::island::Island::new(
        Arc::clone(&package.model),
        1,
        false,
        there,
    ));
    runtime.world.entity_mut(second).insert(Shows(Arc::clone(&package)));
    runtime.world.resource_mut::<Player>().island = Some(first);
    let mut log = Log::new(Vec::new());
    log.begin(&Header {
        scenario: "eyes".into(),
        rate: RATE,
        seed: 1,
        avatars: vec!["eyes".into(), "eyes".into()],
    });
    let mut watch = Watch::default();
    for frame in 1..=13 * RATE {
        if frame == 10 * RATE + 1 {
            there.pos = [0.0, 0.0, -1.5];
            runtime.island_mut(1).origin = there;
        }
        runtime.step(1.0 / RATE as f32);
        log.at(frame, RATE);
        watch.look(&mut runtime, &mut log);
    }
    text(log)
}

#[test]
fn the_log_of_a_runtime() {
    let log = eyes_run();
    assert!(log.starts_with(r#"{"format":1,"scenario":"eyes","rate":30,"seed":1,"avatars":["eyes","eyes"]}"#));
    let lines = parsed(&log);
    let blinks = |who| -> Vec<u64> { of(&lines, who, "blink").filter_map(|l| l["f"].as_u64()).collect() };
    let (one, two) = (blinks("avatar 1"), blinks("avatar 2"));
    assert!(!one.is_empty() && !two.is_empty() && one != two, "{one:?} {two:?}");
    let lids: Vec<f64> = (of(&lines, "avatar 1", "lids").filter_map(|l| l["value"].as_f64())).collect();
    assert!(lids.windows(2).any(|w| w[0] > 0.9 && w[1] < w[0]), "{lids:?}");
    assert_eq!(lids.last().copied().map(|l| l < 0.9), Some(true));
    assert!(lids.iter().skip(1).any(|&l| l == 0.0), "{lids:?}");
    let looks: Vec<&Value> = of(&lines, "avatar 1", "looks_at").collect();
    let seen = |l: &&Value| l["value"] == "avatar 2" && l["t"].as_f64() < Some(10.0);
    assert!(looks.iter().any(seen), "{looks:?}");
    assert_eq!(looks.last().map(|l| &l["value"]), Some(&Value::Null), "{looks:?}");
    assert_eq!(
        of(&lines, "avatar 1", "eyes").next().map(|l| &l["value"]),
        Some(&"own".into())
    );
    assert!(of(&lines, "player", "at").count() >= 1);
}

/// An avatar with an animator, whose first parameter is changed after 1 s.
fn animator_run() -> (String, String) {
    let package = package(civbb_corpus::generate(&civbb_corpus::bloated()));
    let mut runtime = Runtime::default();
    runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    let controller = package.model.controller().expect("an animator");
    let entries = &controller.state.entries;
    let k = entries.iter().position(|e| !e.name.starts_with("platform/"));
    let k = k.expect("a parameter of the avatar's own");
    let mut log = Log::new(Vec::new());
    let mut watch = Watch::default();
    // Before the first step, as a run's frame 0.
    watch.look(&mut runtime, &mut log);
    for frame in 1..=2 * RATE {
        if frame == RATE {
            let other = 1.0 - runtime.islands()[0].params()[k];
            runtime.island_mut(0).set_param(k as u32, other);
        }
        runtime.step(1.0 / RATE as f32);
        log.at(frame, RATE);
        watch.look(&mut runtime, &mut log);
    }
    (text(log), format!("param {}", entries[k].name))
}

#[test]
fn animator_states_are_in_the_log() {
    let (log, param) = animator_run();
    let lines = parsed(&log);
    let state = |l: &&Value| l["key"].as_str().is_some_and(|k| k.starts_with("state "));
    let state = lines.iter().find(state).expect("a layer's state");
    assert!(state["value"].as_str().is_some_and(|s| !s.is_empty()), "{state}");
    let early = |l: &Value| l["f"] == 0 && l["key"] == "hidden";
    assert!(!lines.iter().any(early), "nothing is drawn before the first step");
    let values: Vec<&Value> = of(&lines, "avatar 1", &param).collect();
    assert!(values.len() >= 2, "{param}: {values:?}");
}

#[test]
fn a_log_is_the_same_for_the_same_run() {
    assert_eq!(eyes_run(), eyes_run());
    assert_eq!(animator_run().0, animator_run().0);
}

#[test]
fn a_log_answers_questions() {
    let mut log = Log::new(Vec::new());
    log.begin(&Header {
        scenario: "s".into(),
        rate: 10,
        seed: 0,
        avatars: vec!["eyes".into()],
    });
    log.value("avatar 2", "lids", 0.0, 0.1);
    log.at(10, 10);
    log.event("avatar 2", "blink", &[]);
    log.value("avatar 2", "lids", 1.0, 0.1);
    log.value("player", "view", "first", 0.0);
    log.at(30, 10);
    log.event("step 3", "failed", &[("why", "blocked".into())]);
    log.value("avatar 2", "lids", 0.0, 0.1);
    let log = text(log);
    let ask = |args: &[&str]| query(&log, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>());

    let summary = ask(&[]).expect("a summary");
    let mut lines = summary.lines();
    assert!(lines.next().is_some_and(|l| l.contains("\"format\":1")));
    assert_eq!(lines.next(), Some("last t 3"));
    assert!(lines.next().is_some_and(|l| l.contains("blocked")), "{summary}");
    assert!(
        summary.contains("blink x1 at 1") && summary.contains("lids 0..1"),
        "{summary}"
    );

    let blinks = ask(&["avatar=2", "blink"]).expect("lines");
    assert_eq!(
        blinks,
        "{\"f\":10,\"t\":1.0,\"who\":\"avatar 2\",\"event\":\"blink\"}\n"
    );
    assert_eq!(ask(&["who=player", "0..0.5"]).expect("lines"), "");
    let changed = ask(&["changed", "0.5..1.2"]).expect("changes");
    assert_eq!(changed, "avatar 2 lids: 0.0 -> 1.0\nplayer view: - -> \"first\"\n");

    let error = query(&format!("{log}nonsense\n"), &[]).expect_err("not JSON");
    let n = log.lines().count() + 1;
    assert!(error.starts_with(&format!("line {n}:")), "{error}");
}

#[test]
fn eyes_that_are_not_their_own_are_taken_back() {
    let mut avatar = civbb_corpus::generate(&civbb_corpus::bloated());
    civbb_corpus::eyes::add(&mut avatar, true);
    let mut entry = Entry::new("EyeTrackingActive", EntryKind::Bool, 0.0);
    entry.external = true;
    let k = avatar.state.entries.len() as u32;
    avatar.state.entries.push(entry);
    let package = package(avatar);
    let mut runtime = Runtime::default();
    runtime.add_eyes();
    runtime.spawn_package(&package, 0, true, Pose::IDENTITY);
    let mut log = Log::new(Vec::new());
    let mut watch = Watch::default();
    for frame in 1..=RATE {
        if frame == RATE / 2 {
            runtime.island_mut(0).set_param(k, 1.0);
        }
        runtime.step(1.0 / RATE as f32);
        log.at(frame, RATE);
        watch.look(&mut runtime, &mut log);
    }
    let lines = parsed(&text(log));
    for key in ["lids", "look"] {
        let values: Vec<&Value> = of(&lines, "avatar 1", key).map(|l| &l["value"]).collect();
        assert!(values.len() >= 2 && !values[0].is_null(), "{key}: {values:?}");
        assert!(values.last().is_some_and(|v| v.is_null()), "{key}: {values:?}");
    }
    let eyes: Vec<&Value> = of(&lines, "avatar 1", "eyes").map(|l| &l["value"]).collect();
    assert_eq!(eyes, ["own", "animated"]);
}

#[test]
fn what_scripts_say_is_in_the_log() {
    // "hi" in the first frame, a trap in the second.
    let body = r#"(data (i32.const 0) "h\00i\00") (global $said (mut i32) (i32.const 0))
        (func (export "update")
          (if (global.get $said) (then unreachable))
          (global.set $said (i32.const 1))
          (call $log (i32.const 0) (i32.const 2)))"#;
    let world = world_of(Vec::new(), module(&["log"], body), Default::default());
    let mut runtime = Runtime::default();
    // With it the scripts are waited for.
    runtime.world.insert_resource(Fixed {
        step: 1.0 / RATE as f32,
        seed: 1,
    });
    runtime.add_player();
    runtime.add_world(&world);
    let mut log = Log::new(Vec::new());
    let mut watch = Watch::default();
    until(&mut runtime, 1.0 / RATE as f32, |r| scripts(r).trouble().is_some());
    watch.look(&mut runtime, &mut log);
    runtime.step(1.0 / RATE as f32);
    watch.look(&mut runtime, &mut log);
    let lines = parsed(&text(log));
    let said: Vec<&Value> = of(&lines, "scripts", "line").map(|l| &l["text"]).collect();
    assert_eq!(said.len(), 1, "{lines:?}");
    assert!(said[0].as_str().is_some_and(|s| s.contains("hi")), "{said:?}");
    assert_eq!(of(&lines, "scripts", "trouble").count(), 1, "{lines:?}");
}

#[test]
fn cameras_are_read() {
    let text = |rest: &str| format!("avatars = [\"eyes\"]\ncopies = 2\n{rest}");
    // The ADR's.
    let examples = r#"cameras = [
    { name = "eyes2", frame = "eyes", of = 2 },
    { name = "side", frame = "whole", of = 1, yaw = 90, up = 10 },
    { name = "round", frame = "whole", of = 1, yaw = 30, away = 4 },
    { name = "gate", at = [0, 2, 6], to = [0, 1, 0], fov = 40 },
    { name = "behind", view = "third" },
]"#;
    let read = Scenario::read(&text(examples)).expect("the examples");
    let names: Vec<&str> = read.cameras.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["eyes2", "side", "round", "gate", "behind"]);

    let second = |camera: &str| {
        let list = format!("cameras = [{{ name = \"a\", view = \"third\" }}, {{ {camera} }}]");
        Scenario::read(&text(&list)).expect_err(camera)
    };
    for (camera, named) in [
        (r#"name = "b""#, "exactly one"),
        (r#"name = "b", frame = "head", of = 1, view = "third""#, "exactly one"),
        (r#"name = "b", frame = "head""#, "`of`"),
        (r#"name = "b", frame = "head", of = 3"#, "no avatar 3"),
        (r#"name = "b", at = [0, 1, 0], to = [1, 1, 0], yaw = 3"#, "`yaw`"),
        (r#"name = "b", view = "first""#, "view = \"first\""),
        (r#"name = "b", view = "third", fov = 4"#, "`fov`"),
        (r#"name = "b", view = "third", fov = 121"#, "`fov`"),
        (r#"name = "b", frame = "head", of = 1, up = 89.5"#, "`up`"),
        (r#"name = "b", at = [0, 1, 0], to = [0, 1, 0]"#, "`to`"),
        (r#"name = "b", at = [0, 1, 0], to = [0, 4, 0]"#, "`to`"),
        (r#"name = "b-c", view = "third""#, "name"),
        (r#"name = "a", view = "third""#, "second camera"),
    ] {
        let why = second(camera);
        assert!(why.starts_with("camera 2: ") && why.contains(named), "{camera}: {why}");
    }
    let many: Vec<String> = (0..17)
        .map(|k| format!("{{ name = \"c{k}\", view = \"third\" }}"))
        .collect();
    let why = Scenario::read(&text(&format!("cameras = [{}]", many.join(", ")))).expect_err("17");
    assert!(why.contains("more than 16"), "{why}");
    let taken = r#"cameras = [{ name = "eyes2", view = "third" }]
steps = [{ picture = "near" }, { picture = "near-eyes2" }]"#;
    let why = Scenario::read(&text(taken)).expect_err("one file twice");
    assert!(why.contains("near-eyes2"), "{why}");
}

#[test]
fn diffs_are_read() {
    let text = |rest: &str| format!("avatars = [\"eyes\"]\ncopies = 2\n{rest}");
    let steps = r#"cameras = [{ name = "eyes2", frame = "eyes", of = 2 }]
steps = [{ picture = "a" }, { picture = "b" }, { picture = "twice" }, { picture = "twice" }]"#;
    // The ADR's, one of two picture names, one of a time and a name.
    let examples = r#"diffs = [
    { name = "blink", between = [14.0, 14.1], camera = "eyes2" },
    { name = "turn", between = ["a", "b"] },
    { name = "since-then", between = [0, "b"], camera = "eyes2" },
]"#;
    let read = Scenario::read(&text(&format!("{steps}\n{examples}"))).expect("the examples");
    assert_eq!(read.diffs.len(), 3);

    let second = |diff: &str| {
        let list = format!("diffs = [{{ name = \"x\", between = [1, 2] }}, {{ {diff} }}]");
        Scenario::read(&text(&format!("{steps}\n{list}"))).expect_err(diff)
    };
    for (diff, named) in [
        (r#"name = "y", between = [1, 2], camera = "eye""#, "there are: eyes2"),
        (r#"name = "y", between = ["a", "c"]"#, "no step takes a picture `c`"),
        (r#"name = "y", between = ["a", "twice"]"#, "2 steps take"),
        (r#"name = "y", between = [1]"#, "two moments"),
        (r#"name = "y", between = [1, 2, 3]"#, "two moments"),
        (r#"name = "y", between = [1, 1.0]"#, "twice"),
        (r#"name = "y", between = ["a", "a"]"#, "twice"),
        (r#"name = "y", between = [1, nan]"#, "seconds from 0"),
        (r#"name = "y", between = [-0.1, 2]"#, "seconds from 0"),
        (r#"name = "x", between = [3, 4]"#, "second difference"),
        (r#"name = "y z", between = [1, 2]"#, "name"),
        (r#"name = "y", between = [1, 2], size = 1"#, "size"),
    ] {
        let why = second(diff);
        assert!(why.starts_with("diff 2: ") && why.contains(named), "{diff}: {why}");
    }
    let many: Vec<String> = (0..101)
        .map(|k| format!("{{ name = \"d{k}\", between = [1, 2] }}"))
        .collect();
    let why = Scenario::read(&text(&format!("diffs = [{}]", many.join(", ")))).expect_err("101");
    assert!(why.contains("more than 100"), "{why}");
}

#[test]
fn films_are_read() {
    let text = |rest: &str| format!("avatars = [\"eyes\"]\ncopies = 2\n{rest}");
    let cameras = r#"cameras = [{ name = "eyes2", frame = "eyes", of = 2 }]"#;
    // The ADR's.
    let examples = r#"sheets = [{ name = "blinks", camera = "eyes2", from = 14, to = 15, every = 0.1 }]
videos = [{ name = "walk", from = 2, to = 8 }]
curves = [{ name = "lids", camera = "eyes2", who = "avatar 2", material = "EyeWhite" }]"#;
    Scenario::read(&text(&format!("{cameras}\n{examples}"))).expect("the examples");

    let refused = |kind: &str, first: &str, film: &str, named: &str| {
        let list = format!("{kind}s = [{{ {first} }}, {{ {film} }}]");
        let why = Scenario::read(&text(&format!("{cameras}\n{list}"))).expect_err(film);
        assert!(
            why.starts_with(&format!("{kind} 2: ")) && why.contains(named),
            "{film}: {why}"
        );
    };
    let sheet = |film: &str, named: &str| refused("sheet", r#"name = "x", every = 1"#, film, named);
    for (film, named) in [
        (r#"name = "y", every = 1, camera = "eye""#, "there are: eyes2"),
        (r#"name = "y", every = 1, from = 2, to = 1"#, "after `to`"),
        (r#"name = "y", every = 1, from = nan"#, "seconds from 0"),
        (r#"name = "y", every = 1, to = -0.1"#, "seconds from 0"),
        (r#"name = "y""#, "`every`"),
        (r#"name = "y", every = 0"#, "`every`"),
        (r#"name = "y", every = nan"#, "`every`"),
        (r#"name = "y", every = 0.1, from = 0, to = 10"#, "more than 100"),
        (r#"name = "x", every = 1"#, "of this name"),
        (r#"name = "X", every = 1"#, "of this name"),
        (r#"name = "y z", every = 1"#, "name"),
        (r#"name = "y", every = 1, size = 1"#, "size"),
    ] {
        sheet(film, named);
    }
    let many = |kind: &str, count: usize, rest: &str| {
        let list: Vec<String> = (0..count)
            .map(|k| format!("{{ name = \"{kind}{k}\"{rest} }}"))
            .collect();
        format!("{kind}s = [{}]\n", list.join(", "))
    };
    let video = |film: &str, named: &str| refused("video", r#"name = "x""#, film, named);
    for (film, named) in [
        (r#"name = "y", camera = "eye""#, "there are: eyes2"),
        (r#"name = "y", from = 2, to = 1"#, "after `to`"),
        (r#"name = "y", to = nan"#, "seconds from 0"),
        (r#"name = "x""#, "of this name"),
        (r#"name = "y", every = 1"#, "every"),
        (r#"name = "../y""#, "name"),
    ] {
        video(film, named);
    }
    let why = Scenario::read(&text(&many("video", 5, ""))).expect_err("5");
    assert!(why.contains("more than 4"), "{why}");
    let curve = |film: &str, named: &str| refused("curve", r#"name = "x", who = "world""#, film, named);
    for (film, named) in [
        (r#"name = "y", who = "world", camera = "eye""#, "there are: eyes2"),
        (r#"name = "y", who = "world", from = 2, to = 1"#, "after `to`"),
        (r#"name = "y", who = "world", from = nan"#, "seconds from 0"),
        (r#"name = "y""#, "`who`"),
        (r#"name = "y", who = "avatars""#, "`who`"),
        (r#"name = "y", who = "player""#, "`who`"),
        (r#"name = "y", who = "avatar 9""#, "from 1 to 2"),
        (r#"name = "y", who = "avatar 0""#, "`who`"),
        (r#"name = "x", who = "world""#, "of this name"),
        (r#"name = "y", who = "world", every = 1"#, "every"),
    ] {
        curve(film, named);
    }
    let kinds = r#"sheets = [{ name = "walk", every = 1 }]
curves = [{ name = "Walk", who = "world" }]"#;
    let why = Scenario::read(&text(kinds)).expect_err("one name twice");
    assert!(why.starts_with("curve 1: ") && why.contains("of this name"), "{why}");
    let why = Scenario::read(&text(&many("sheet", 21, ", every = 1"))).expect_err("21");
    assert!(why.contains("more than 20"), "{why}");
}
