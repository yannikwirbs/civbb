//! Transitions and sub-state machines as Unity plays them (#278, ADR 0211): the cases of `tests/unity/transitions.txt` and
//! `machines.txt`, exported and recorded by `tools/unity-truth/Assets/Editor/Machines.cs`, go through the same states here,
//! frame by frame.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use civbb_anim::{Controller, Instance};
use civbb_pipeline::{Limits, import};
use serde::Deserialize;

/// The current state, the next one, the progress of the cross-fade and the triggers still set.
type Frame = (String, Option<String>, f32, Vec<String>);

#[derive(Deserialize)]
struct Recording {
    cases: BTreeMap<String, Vec<Frame>>,
}

/// Per case, how our frames differ from Unity's, as lines of both.
fn differences(cases: &Path) -> (usize, Vec<String>) {
    let read = |ext: &str| std::fs::read(cases.with_extension(ext)).expect("recorded");
    let text = String::from_utf8(read("txt")).expect("UTF-8");
    let text = format!("\n{text}").replace('\r', "");
    let recording: Recording = serde_json::from_slice(&read("json")).expect("parses");
    let avatar = import(&read("glb"), &Limits::default(), |_| None)
        .expect("imports")
        .avatar;
    civbb_format::validate(&avatar, &civbb_format::Caps::default(), |_| true).expect("valid");
    let c = Controller::new(&avatar).expect("an animator");
    let layers = &avatar.animator.as_ref().expect("an animator").layers;
    let mut different = Vec::new();
    for case in text.split("\ncase ").skip(1) {
        let name = case.lines().next().expect("a name").trim();
        let play = case
            .lines()
            .find_map(|l| l.trim().strip_prefix("play "))
            .expect("played");
        let (dt, sets) = play.split_once(':').expect("a time");
        let dt: f32 = dt.parse().expect("seconds");
        let layer = layers
            .iter()
            .position(|l| avatar.animator.as_ref().unwrap().groups[l.group as usize].name == name);
        let layer = layer.expect("exported");
        let state = |s: u32| layers[layer].state_machine.states[s as usize].name.clone();
        let mut i = Instance::new(&c, true);
        let mut frames = Vec::new();
        for set in sets.split('|') {
            for word in set.split_whitespace() {
                let (param, value) = match (word.strip_prefix('-'), word.split_once('=')) {
                    (Some(off), _) => (off, 0.0),
                    (_, Some((p, v))) => (p, v.parse().expect("a number")),
                    _ => (word, 1.0),
                };
                let param = c.param(&format!("{name}/{param}")).expect("a parameter");
                i.params[param as usize] = value;
            }
            i.update(&c, dt);
            let run = i.layer(layer).expect("running");
            let entries = avatar.state.entries.iter().enumerate();
            let set = entries.filter_map(|(n, e)| {
                let p = e.name.strip_prefix(name)?.strip_prefix("/t")?;
                (i.params[n] != 0.0).then(|| format!("t{p}"))
            });
            let to = run.active.as_ref().map(|a| state(a.to.state));
            let progress = run.active.as_ref().map_or(0.0, |a| a.progress);
            frames.push((state(run.current), to, progress, set.collect()));
        }
        let unity = &recording.cases[name];
        let same = |(a, b): (&Frame, &Frame)| (&a.0, &a.1, &a.3) == (&b.0, &b.1, &b.3) && (a.2 - b.2).abs() < 2e-3;
        if frames.len() != unity.len() || !frames.iter().zip(unity).all(same) {
            let line = |f: &[Frame]| -> String {
                let each = f.iter().map(|(from, to, p, t)| match to {
                    Some(to) => format!("{from}>{to}{p:.2}{}", t.concat()),
                    None => format!("{from}{}", t.concat()),
                });
                each.collect::<Vec<_>>().join(" ")
            };
            different.push(format!("{name}\n  unity {}\n  ours  {}", line(unity), line(&frames)));
        }
    }
    (recording.cases.len(), different)
}

fn goes_through_the_states_unity_goes_through(recording: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/unity");
    let (cases, different) = differences(&path.join(recording));
    assert!(cases > 100);
    assert!(
        different.is_empty(),
        "{} differ:\n{}",
        different.len(),
        different.join("\n")
    );
}

#[test]
fn transitions_go_as_in_unity() {
    goes_through_the_states_unity_goes_through("transitions");
}

#[test]
fn sub_state_machines_go_as_in_unity() {
    goes_through_the_states_unity_goes_through("machines");
}

/// The same for recordings outside the repo: `CIVBB_MACHINES=<path without extension>`.
#[test]
#[ignore = "for fitting: needs a recording"]
fn a_recording_of_machines() {
    let path = PathBuf::from(std::env::var("CIVBB_MACHINES").expect("CIVBB_MACHINES"));
    let (cases, different) = differences(&path);
    println!("{} of {cases} differ\n{}", different.len(), different.join("\n"));
}
