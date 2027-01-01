//! The scenarios of `scenarios/` that watch open bugs, the mirror and fading toggles, and the steps that press menu
//! entries, turn dials and resize the window (ADRs 0312, 0316). Skips without a graphics device.

use civbb_client::play::judge::judged;
use civbb_client::play::scenario::Scenario;

use crate::scenarios::{device, file, folder};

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
