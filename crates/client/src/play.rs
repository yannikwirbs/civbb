//! Scripted scenarios (ADR 0312): what a scenario is, the log of what happened, and questions to that log.

pub mod log;
mod pictures;
pub mod query;
pub mod run;
pub mod scenario;
mod steps;
pub mod watch;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use scenario::Scenario;

/// How `civbb-client play` is called.
pub const USAGE: &str =
    "civbb-client play <scenario.toml> [--out <dir>] [--show]\n       civbb-client play query <run folder> [filters]";

/// `civbb-client play`: exit code 0, 1 where the run failed, 2 where it could not be read.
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
    let out = out.unwrap_or_else(|| Path::new("target/play").join(&name));
    match run::play(&scenario, &name, &out, show) {
        Ok(played) if played.failed.is_empty() => {
            let seconds = f64::from(played.frames) / f64::from(scenario.rate);
            let log = out.join(run::LOG);
            println!(
                "{name}: {seconds:.1} s, {} pictures, {}",
                played.pictures,
                log.display()
            );
            ExitCode::SUCCESS
        }
        Ok(played) => {
            for why in &played.failed {
                eprintln!("{name}: {why}");
            }
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{name}: {e}");
            ExitCode::FAILURE
        }
    }
}
