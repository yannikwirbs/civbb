//! Which tree the gate passed on, so that the pre-push hook doesn't run it again for exactly that one (ADR 0206).

use std::io::{IsTerminal, Read};
use std::path::PathBuf;

use crate::{ci, quiet, root};

/// Per checkout: a sprint worktree has no `corpus/local`, so its gate runs fewer tests than the main checkout's.
fn record() -> PathBuf {
    root().join("target/gate-passed")
}

/// What a gate that starts now runs on: the tree of `HEAD` and the compiler, or `None` when a file is changed or
/// untracked.
pub fn state() -> Result<Option<String>, String> {
    if !quiet("git", &["status", "--porcelain", "--untracked-files=all"])?.is_empty() {
        return Ok(None);
    }
    Ok(Some(line(&tree("HEAD")?, &quiet("rustc", &["-vV"])?)))
}

/// Notes that the gate passed on `before`, its [`state`] when it started, unless the checkout changed meanwhile.
pub fn note(before: Option<String>) -> Result<(), String> {
    let Some(passed) = before.filter(|b| state().is_ok_and(|now| now.as_ref() == Some(b))) else {
        return Ok(());
    };
    std::fs::write(record(), passed).map_err(|e| format!("{}: {e}", record().display()))
}

/// The gate for the pre-push hook, whose stdin names what is pushed: skipped if all of that is the tree it passed on.
pub fn pre_push() -> Result<(), String> {
    let mut refs = String::new();
    if !std::io::stdin().is_terminal() {
        (std::io::stdin().read_to_string(&mut refs)).map_err(|e| format!("stdin: {e}"))?;
    }
    let passed = std::fs::read_to_string(record()).unwrap_or_default();
    let rustc = quiet("rustc", &["-vV"])?;
    let known = |commit: &str| tree(commit).is_ok_and(|t| line(&t, &rustc) == passed);
    if skips(&refs, known) {
        eprintln!("xtask: pre-push: the gate has passed on this tree");
        return Ok(());
    }
    ci()
}

/// Whether every pushed ref (`<local ref> <local commit> <remote ref> <remote commit>` a line) has a `known` tree.
fn skips(refs: &str, known: impl Fn(&str) -> bool) -> bool {
    let mut commits = refs.lines().map(|l| l.split_whitespace().nth(1)).peekable();
    commits.peek().is_some() && commits.all(|c| c.is_some_and(&known))
}

fn tree(commit: &str) -> Result<String, String> {
    quiet("git", &["rev-parse", "--verify", &format!("{commit}^{{tree}}")])
}

fn line(tree: &str, rustc: &str) -> String {
    format!("{}\n{}\n", tree.trim(), rustc.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_push_of_known_trees_skips_the_gate() {
        let known = |c: &str| c == "aaa";
        assert!(skips("refs/heads/main aaa refs/heads/main bbb\n", known));
        assert!(!skips("refs/heads/main bbb refs/heads/main aaa\n", known));
        assert!(!skips(
            "refs/heads/a aaa refs/heads/a 000\nrefs/heads/b bbb refs/heads/b 000\n",
            known
        ));
        assert!(!skips("", known), "nothing known about what is pushed");
        assert!(!skips("refs/heads/main\n", known));
    }
}
