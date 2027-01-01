//! The scenarios of `scenarios/` that watch open bugs, the mirror and fading toggles, and the steps that press menu
//! entries, turn dials and resize the window (ADRs 0312, 0316). Skips without a graphics device.

use civbb_client::play::judge::judged;
use civbb_client::play::run::LOG;
use civbb_client::play::scenario::Scenario;

use crate::scenarios::{device, done, file, folder, held, passes, played, values};

/// As `passes` there, but the known bugs are exactly these issues, in order. A scenario that fails here has a bug
/// that is gone: take its `known` out.
fn knows(name: &str, issues: &[u32]) {
    if !device() {
        return;
    }
    let scenario = Scenario::read(&file(&format!("{name}.toml"))).expect("a scenario");
    let out = folder(name);
    let run = judged(&scenario, name, &out, false).expect("set up");
    assert_eq!(run.played.failed, Vec::<String>::new(), "{}", out.display());
    assert_eq!(run.verdict.failed, [], "{}", out.display());
    let known = &run.verdict.known;
    assert_eq!((known.len(), run.verdict.unchecked), (issues.len(), 0), "{known:#?}");
    let named = known.iter().zip(issues);
    let named = named.map(|(text, issue)| text.starts_with(&format!("known #{issue}: ")));
    assert!(named.clone().all(|n| n), "{known:#?}");
}

#[test]
fn first_person() {
    knows("first_person", &[373, 373, 371]);
}

#[test]
fn orbit() {
    knows("orbit", &[377, 372]);
}

#[test]
fn mirror() {
    passes("mirror");
}

const LEAN: &str = "avatars = [\"lean\"]\nsize = [320, 180]\nrate = 30\n";

#[test]
fn menu_entries_are_pressed_by_name() {
    // The dial again after a resize to another shape and after the menu was moved aside.
    let text = format!(
        r#"{LEAN}
steps = [
    {{ menu = ["Page 0", "Prop_0"] }}, {{ mark = "on" }},
    {{ menu = ["Locomotion", "Vignette"] }}, {{ dial = 0.25 }},
    {{ resize = [640, 200] }},
    {{ menu = ["Locomotion", "Vignette"] }}, {{ dial = 0.5 }},
    {{ key = {{ press = "ArrowRight" }} }}, {{ key = {{ press = "ArrowRight" }} }},
    {{ menu = ["Locomotion", "Vignette"] }}, {{ dial = 0.75 }},
]
"#
    );
    let Some((run, _, lines, _)) = played("menu", &text) else {
        return;
    };
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    let prop: Vec<Option<f64>> = values(&lines, "avatar 1", "param Prop_0")
        .iter()
        .map(|v| v.1.as_f64())
        .collect();
    assert_eq!(prop, [Some(0.0), Some(1.0)]);
    let number = |who, key, step| held(&lines, who, key, done(&lines, step)).as_f64().expect("a number");
    for (step, vignette) in [(4, 0.25), (7, 0.5), (11, 0.75)] {
        let now = number("player", "vignette", step);
        assert!((now - vignette).abs() <= 0.01, "step {step}: {now}");
        assert_eq!(number("menu", "open", step), 0.0, "step {step}");
    }
}

#[test]
fn a_menu_name_that_is_not_there_fails_the_run() {
    let fails = |test: &str, steps: &str, why: &str| {
        let (run, ..) = played(test, &format!("{LEAN}steps = [{steps}]\n"))?;
        let failed = run.failed.join("; ");
        assert!(run.failed.len() == 1 && failed.contains(why), "{failed}");
        Some(())
    };
    let name = r#"{ menu = ["Page 0", "Hat"] }"#;
    if fails("no-name", name, "no `Hat` here, only `Outfit_0`, `").is_none() {
        return;
    }
    let through = r#"{ menu = ["Page 0", "Prop_0", "Hat"] }"#;
    fails("no-page", through, "`Prop_0` is no page");
    fails(
        "no-dial",
        r#"{ menu = ["Locomotion"] }, { dial = 0.5 }"#,
        "no dial is open",
    );
}

#[test]
fn a_menu_dial_or_resize_step_out_of_range_is_refused() {
    let read = |step: &str| Scenario::read(&format!("{LEAN}steps = [{step}]\n")).map(drop);
    for (step, why) in [
        ("{ menu = [] }", "`menu` takes 1 to 8 names"),
        (
            r#"{ menu = ["1", "2", "3", "4", "5", "6", "7", "8", "9"] }"#,
            "`menu` takes 1 to 8 names",
        ),
        ("{ dial = 1.5 }", "`dial` is 0 to 0.99"),
        ("{ dial = nan }", "`dial` is 0 to 0.99"),
        ("{ resize = [0, 5] }", "`resize` is 16 to 4096"),
    ] {
        let said = read(step).expect_err(step);
        assert!(said.contains(why), "{step}: {said}");
    }
}

#[test]
fn fade() {
    if !device() {
        return;
    }
    let scenario = Scenario::read(&file("fade.toml")).expect("a scenario");
    let out = folder("fade");
    let run = judged(&scenario, "fade", &out, false).expect("set up");
    assert_eq!(run.played.failed, Vec::<String>::new(), "{}", out.display());
    assert_eq!(run.verdict.failed, [], "{}", out.display());
    let log = std::fs::read_to_string(out.join(LOG)).expect("a log");
    let lines = log.lines().map(|l| serde_json::from_str(l).expect("a JSON line"));
    let lines: Vec<serde_json::Value> = lines.collect();
    // Every mesh is drawn at both pictures in the fades, the prop too, which the outfit may hide from the camera.
    let hidden = |step| {
        held(&lines, "avatar 1", "hidden", done(&lines, step))
            .as_array()
            .map(Vec::len)
    };
    assert_eq!([2, 5, 7, 9].map(hidden), [Some(1), Some(0), Some(0), Some(1)]);
}
