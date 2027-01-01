//! A scenario played and judged (ADR 0316), with pictures around what failed.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::expect::{Failure, Verdict, judge};
use super::run::{self, LOG, Played};
use super::scenario::{GENERATED, Scenario};

/// The folder, in the run's, of a run played again.
pub(super) const AROUND: &str = "around";
/// Seconds before and after a failure's time that get a picture too.
const MARGIN: f64 = 0.2;
/// The most pictures of a run played again.
const PICTURES: usize = 12;

/// What a run came to, and what its expectations.
#[derive(Clone, Debug, Default)]
pub struct Judged {
    /// The run itself.
    pub played: Played,
    /// Empty where the run failed: that one is not judged.
    pub verdict: Verdict,
    /// Where the pictures around the failures are.
    pub around: Option<PathBuf>,
}

/// The first file of the scenario that isn't there and needs no one to fix the scenario: it is not in the repo.
pub fn missing(scenario: &Scenario) -> Option<String> {
    let avatars = (scenario.avatars.iter()).filter(|a| !GENERATED.contains(&a.as_str()));
    let key = scenario.key.iter().map(|k| k.to_string_lossy().into_owned());
    let world = scenario.world.iter().filter(|w| *w != "test");
    let mut files = avatars.cloned().chain(key).chain(world.cloned());
    files.find(|path| {
        let local = path.replace('\\', "/");
        (local.starts_with("corpus/local/") || local.starts_with("out/")) && !Path::new(path).exists()
    })
}

/// Deletes what an earlier run played again.
fn forget(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Ok(());
    }
    run::clear(folder)?;
    // Only if nothing else is in it.
    let _ = std::fs::remove_dir(folder);
    Ok(())
}

fn read(folder: &Path) -> Result<String, String> {
    let path = folder.join(LOG);
    std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The log without the lines that say a picture was saved or a film has ended.
fn without_pictures(log: &str) -> impl Iterator<Item = &str> {
    let kept = |v: Value| v["event"] != "picture" && v["event"] != "film";
    log.lines()
        .filter(move |line| serde_json::from_str::<Value>(line).map_or(true, kept))
}

/// The times of pictures around what failed, in a run of `end` seconds: at most [`PICTURES`]. The first time of every
/// failure comes first, then what is [`MARGIN`] before and after those, then all other times with theirs.
fn around(failed: &[Failure], end: f64) -> Vec<f32> {
    let near = |t: f64| [t - MARGIN, t + MARGIN];
    let firsts = failed.iter().filter_map(|f| f.times.first().copied());
    let rest = (failed.iter().flat_map(|f| &f.times)).flat_map(|&t| {
        let [before, after] = near(t);
        [t, before, after]
    });
    let mut times = Vec::new();
    for t in firsts.clone().chain(firsts.flat_map(near)).chain(rest) {
        let t = t.clamp(0.0, end) as f32;
        if times.len() < PICTURES && !times.contains(&t) {
            times.push(t);
        }
    }
    times.sort_by(f32::total_cmp);
    times
}

/// Plays `scenario`, named `name`, into the folder `out` and judges it by its expectations. A run that was judged and
/// failed is played again with pictures around the times of what failed, but not in a window (`show`).
pub fn judged(scenario: &Scenario, name: &str, out: &Path, show: bool) -> Result<Judged, String> {
    let again = out.join(AROUND);
    let played = run::play(scenario, name, out, show)?;
    // Not before: a run that is refused leaves the earlier one whole.
    forget(&again)?;
    let mut judged = Judged {
        played,
        ..Judged::default()
    };
    if !judged.played.failed.is_empty() || scenario.expect.is_empty() {
        return Ok(judged);
    }
    let log = read(out)?;
    let folder = (!show).then_some(out);
    let frames = judged.played.frames;
    judged.verdict = judge(&scenario.expect, &log, frames, scenario.clock(), folder)?;
    let end = scenario.clock().time(frames);
    let pictures = around(&judged.verdict.failed, end);
    if show || pictures.is_empty() {
        return Ok(judged);
    }
    let scenario = Scenario {
        pictures,
        diffs: Vec::new(),
        films: Vec::new(),
        ..scenario.clone()
    };
    // What the pictures or differences of the first run kept going is in its log.
    let second = run::play_to(&scenario, name, &again, false, frames)?;
    let failure = |text| Failure {
        text,
        times: Vec::new(),
    };
    // A second run that failed has a log of its own kind: why it did is what to say.
    if !second.failed.is_empty() {
        let why = second.failed.iter().map(|why| failure(format!("played again: {why}")));
        judged.verdict.failed.extend(why);
    } else if !without_pictures(&log).eq(without_pictures(&read(&again)?)) {
        judged
            .verdict
            .failed
            .push(failure("played again it went differently".into()));
    }
    judged.around = Some(again);
    Ok(judged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: f64) -> Failure {
        Failure {
            text: String::new(),
            times: vec![t],
        }
    }

    #[test]
    fn every_failure_gets_a_picture() {
        let failed: Vec<Failure> = (1..=8).map(|t| at(f64::from(t))).collect();
        let times = around(&failed, 10.0);
        assert!(times.len() <= PICTURES && times.is_sorted(), "{times:?}");
        assert!((1..=8).all(|t| times.contains(&(t as f32))), "{times:?}");

        assert_eq!(around(&[at(0.0)], 10.0), [0.0, 0.2]);
        assert_eq!(around(&[at(10.0)], 10.0), [9.8, 10.0]);
    }
}
