//! Scripted scenarios (ADR 0312): what a scenario is, the log of what happened, and questions to that log.

mod cameras;
pub mod clock;
mod curve;
mod desk;
mod diff;
pub mod expect;
mod films;
pub mod judge;
pub mod log;
mod measure;
mod menu;
mod pictures;
pub mod query;
pub mod run;
pub mod scenario;
mod sheet;
mod steps;
mod video;
pub mod watch;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use scenario::Scenario;

/// How `civbb-client play` is called.
pub const USAGE: &str =
    "civbb-client play <scenario.toml> [--out <dir>] [--show]\n       civbb-client play query <run folder> [filters]";

/// `civbb-client play`: exit code 0, 1 where the run or an expectation failed, 2 where it could not be read, 3 where a
/// file that is not in the repo is missing.
pub fn command(args: &[String]) -> ExitCode {
    let usage = |why: &str| {
        eprintln!("civbb-client: {why}\nusage: {USAGE}");
        ExitCode::from(2)
    };
    if args.first().is_some_and(|a| a == "query") {
        let Some((folder, filters)) = args[1..].split_first() else {
            return usage("`query` needs a run folder");
        };
        let path = Path::new(folder).join(run::LOG);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()));
        return match text.and_then(|log| query::query(&log, filters)) {
            Ok(answer) => {
                println!("{}", answer.trim_end());
                ExitCode::SUCCESS
            }
            Err(e) => usage(&e),
        };
    }
    let (mut file, mut out, mut show) = (None, None, false);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--show" => show = true,
            "--out" => match it.next() {
                Some(dir) => out = Some(PathBuf::from(dir)),
                None => return usage("`--out` needs a folder"),
            },
            a if file.is_none() && !a.starts_with("--") => file = Some(PathBuf::from(a)),
            a => return usage(&format!("unknown argument {a}")),
        }
    }
    let Some(file) = file else {
        return usage("no scenario");
    };
    let read = std::fs::read_to_string(&file).map_err(|e| e.to_string());
    let scenario = match read.and_then(|text| Scenario::read(&text)) {
        Ok(scenario) => scenario,
        Err(e) => return usage(&format!("{}: {e}", file.display())),
    };
    let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let chosen = out.is_none();
    let out = out.unwrap_or_else(|| Path::new("target/play").join(&name));
    if let Some(path) = judge::missing(&scenario) {
        println!("{name}: skipped, {path} is missing");
        return ExitCode::from(3);
    }
    // A killed run's leftovers in a folder the user named may be theirs.
    let swept = if chosen { run::sweep(&scenario, &out) } else { Ok(()) };
    match swept.and_then(|()| judge::judged(&scenario, &name, &out, show)) {
        Ok(judged) => {
            let verdict = &judged.verdict;
            for known in &verdict.known {
                println!("{name}: {known}");
            }
            if verdict.unchecked > 0 {
                let unchecked = verdict.unchecked;
                println!("{name}: {unchecked} picture expectations not checked in a window");
            }
            let expected = verdict.failed.iter().map(|f| &f.text);
            let failed: Vec<&String> = judged.played.failed.iter().chain(expected).collect();
            if failed.is_empty() {
                println!(
                    "{name}: {:.1} s, {} expectations, {} pictures, {}",
                    scenario.clock().time(judged.played.frames),
                    scenario.expect.len(),
                    judged.played.pictures,
                    out.join(run::LOG).display()
                );
                return ExitCode::SUCCESS;
            }
            for why in failed {
                eprintln!("{name}: {why}");
            }
            if let Some(around) = judged.around {
                eprintln!("{name}: pictures around it: {}", around.display());
            }
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{name}: {e}");
            ExitCode::FAILURE
        }
    }
}
