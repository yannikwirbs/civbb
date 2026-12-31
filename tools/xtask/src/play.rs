//! `cargo xtask play`: plays the scenarios of `crates/client/scenarios` (ADR 0316), several at once.

use std::process::Command;
use std::sync::Mutex;
use std::time::Instant;

use crate::{quiet, root};

/// Where the scenarios are.
const FOLDER: &str = "crates/client/scenarios";
/// Clients at once: with one per core, that many devices have crashed one.
const AT_ONCE: usize = 4;

/// The scenarios to play: all of `there` for no `wanted`, else those, sorted and each once.
fn choose(mut there: Vec<String>, wanted: &[String]) -> Result<Vec<String>, String> {
    there.sort();
    if wanted.is_empty() {
        return Ok(there);
    }
    match wanted.iter().find(|w| !there.contains(w)) {
        Some(unknown) => Err(format!("no scenario `{unknown}`; there are: {}", there.join(", "))),
        None => {
            there.retain(|t| wanted.contains(t));
            Ok(there)
        }
    }
}

/// How many passed, were skipped and failed, by the exit codes; `None` is a program that was killed.
fn count(codes: &[Option<i32>]) -> [usize; 3] {
    let of = |code| codes.iter().filter(|c| **c == Some(code)).count();
    let (passed, skipped) = (of(0), of(3));
    [passed, skipped, codes.len() - passed - skipped]
}

pub fn play(wanted: &[String]) -> Result<(), String> {
    let folder = root().join(FOLDER);
    let entries = std::fs::read_dir(&folder).map_err(|e| format!("{FOLDER}: {e}"))?;
    let mut there = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| format!("{FOLDER}: {e}"))?.path();
        if path.extension().is_some_and(|e| e == "toml") {
            there.extend(path.file_stem().map(|s| s.to_string_lossy().into_owned()));
        }
    }
    let names = choose(there, wanted)?;
    let started = Instant::now();
    // Not `-p`: that builds the dependencies a second time, with other features.
    quiet("cargo", &["build", "--workspace", "--bin", "civbb-client"])?;
    let client = root().join(format!("target/debug/civbb-client{}", std::env::consts::EXE_SUFFIX));
    let next = Mutex::new(names.iter());
    let codes = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(names.len()) {
            scope.spawn(|| {
                loop {
                    // A `while let` would hold the lock while it plays.
                    let name = next.lock().expect("no thread panics").next();
                    let Some(name) = name else {
                        break;
                    };
                    let file = format!("{FOLDER}/{name}.toml");
                    let played = Command::new(&client).args(["play", &file]).current_dir(root()).output();
                    let code = match played {
                        Ok(out) => {
                            let text = [out.stdout, out.stderr].concat();
                            print!("{}", String::from_utf8_lossy(&text));
                            if !matches!(out.status.code(), Some(0 | 1 | 3)) {
                                println!("{name}: {}", out.status);
                            }
                            out.status.code()
                        }
                        Err(e) => {
                            println!("{name}: {}: {e}", client.display());
                            None
                        }
                    };
                    codes.lock().expect("no thread panics").push(code);
                }
            });
        }
    });
    let [passed, skipped, failed] = count(&codes.into_inner().expect("no thread panics"));
    let seconds = started.elapsed().as_secs();
    let summary = format!("{passed} passed, {skipped} skipped, {failed} failed in {seconds} s");
    if failed > 0 || passed == 0 {
        return Err(format!("play: {summary}"));
    }
    println!("xtask: play: {summary}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|&n| n.to_owned()).collect()
    }

    #[test]
    fn names_choose_scenarios() {
        let there = names(&["eyes", "crouch"]);
        assert_eq!(choose(there.clone(), &[]), Ok(names(&["crouch", "eyes"])));
        assert_eq!(choose(there.clone(), &names(&["eyes"])), Ok(names(&["eyes"])));
        assert_eq!(choose(there.clone(), &names(&["eyes", "eyes"])), Ok(names(&["eyes"])));
        let unknown = choose(there, &names(&["eyes", "nonsense"])).expect_err("unknown");
        assert!(
            unknown.contains("`nonsense`") && unknown.contains("crouch, eyes"),
            "{unknown}"
        );
    }

    #[test]
    fn exit_codes_are_counted() {
        let codes = [Some(0), Some(1), Some(2), Some(3), None, Some(0)];
        assert_eq!(count(&codes), [2, 1, 3]);
    }
}
