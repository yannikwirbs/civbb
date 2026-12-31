//! A scenario played and judged (ADR 0316), with pictures around what failed.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::expect::{Failure, Verdict, judge};
use super::run::{self, LOG, Played};
use super::scenario::{GENERATED, Scenario};

/// The folder, in the run's, of a run played again.
const AROUND: &str = "around";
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

/// The log without the lines that say a picture was taken.
fn without_pictures(log: &str) -> impl Iterator<Item = &str> {
    log.lines()
        .filter(|line| serde_json::from_str::<Value>(line).map_or(true, |v| v["event"] != "picture"))
}

/// The times of pictures around what failed, in a run of `end` seconds.
fn around(failed: &[Failure], end: f64) -> Vec<f32> {
    let times = failed.iter().flat_map(|f| &f.times);
    let mut times: Vec<f32> = times
        .flat_map(|t| [t - MARGIN, *t, t + MARGIN])
        .map(|t| t.clamp(0.0, end) as f32)
        .collect();
    times.sort_by(f32::total_cmp);
    times.dedup();
    times.truncate(PICTURES);
    times
}

/// Plays `scenario`, named `name`, into the folder `out` and judges it by its expectations. A run that was judged and
/// failed is played again with pictures around the times of what failed, but not in a window (`show`).
pub fn judged(scenario: &Scenario, name: &str, out: &Path, show: bool) -> Result<Judged, String> {
    let again = out.join(AROUND);
    forget(&again)?;
    let played = run::play(scenario, name, out, show)?;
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
    judged.verdict = judge(&scenario.expect, &log, frames, scenario.rate, folder)?;
    let end = f64::from(frames) / f64::from(scenario.rate);
    let pictures = around(&judged.verdict.failed, end);
    if show || pictures.is_empty() {
        return Ok(judged);
    }
    let scenario = Scenario {
        pictures,
        ..scenario.clone()
    };
    run::play(&scenario, name, &again, false)?;
    if !without_pictures(&log).eq(without_pictures(&read(&again)?)) {
        judged.verdict.failed.push(Failure {
            text: "played again it went differently".into(),
            times: Vec::new(),
        });
    }
    judged.around = Some(again);
    Ok(judged)
}
