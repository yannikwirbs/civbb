# Lessons

General gotchas; read every session. Read a topic file before working in its area:

- `LESSONS-unity.md`: the Unity Editor, the exporter (`tools/unity-exporter`) or ground truth (`tools/unity-truth`).
- `LESSONS-render.md`: `civbb-render`, the viewer, parity renders, shaders or window captures.
- `LESSONS-textures.md`: atlasing, mips, KTX2 or the Basis Universal encoder.
- `LESSONS-parsers.md`: parsers of untrusted input, fuzz targets or native (`-sys`) dependencies.
- `LESSONS-anim.md`: `civbb-anim`, `civbb-dynamics`, constraints, muscles or their tests.
- `LESSONS-data.md`: Booth archives, Blender conversions, GLB files, meshes or goldens.
- `LESSONS-client.md`: `civbb-client` or `civbb-xr`: input, menu, VR session, headset checks.
- `LESSONS-net.md`: the protocol, the node, the client's `net`, `civbb-audio`.
- `LESSONS-release.md`: adding or updating a dependency, `cargo xtask pack`, scripts for users.
- `LESSONS-sprint.md`: coordinating a sprint, full disks, slow builds (not for workers).
- `LESSONS-method.md`: tests meant to catch a bug, refactor pins, measurements, benchmarks, runs of minutes.

Add a line to the matching file whenever something costs more than one attempt.

- Shell: Git Bash rewrites leading-slash args into Windows paths (`gh api repos/...`, not `gh api /repos/...`). A
  `cd` persists into later calls; use absolute paths. `cargo` is on PATH (a shell started before a toolchain
  install may lack it: `export PATH="$HOME/.cargo/bin:$PATH"`).
- `cargo xtask ci 2>&1 | tail -3 && git commit ...` commits even when CI fails: the pipeline's status is `tail`'s.
  Start such Bash calls with `set -o pipefail`. Likewise `a && b >> file` skips the append when `a` fails (a `grep`
  with no match): check that an appended file changed. `set -e` has no effect at the top level of a Bash tool call: a
  failed check there committed on a red gate (only the pre-push hook stopped it). Chain with `&&`, or put the steps in a
  script file, where it works.
- Never `canonicalize()` repo paths on Windows: it adds a verbatim `\\?\` prefix and breaks comparisons with cargo
  metadata paths.
- The workspace globs `crates/*` and `tools/*`: an empty `crates/<name>/` without a `Cargo.toml` breaks every cargo
  command (create the manifest first); a non-crate directory under `tools/` must be in `[workspace] exclude`.
- Write Rust and docs with the Write/Edit tools. Python run from a Bash heredoc turns backslash escapes inside normal
  strings into real characters (`\x02`, `\n` in a Rust literal, `\1` in a path), and a stray quote breaks the
  heredoc. Even a quoted `<<'EOF'` heredoc lost backslashes here, raw strings included (`r'\1'` arrived as byte
  0x01 and was written into sources): write such scripts to the scratchpad with the Write tool and run them.
- Scripted fixes keyed on compiler error lines: one fixer per build round. A second fixer in the same round reads
  line numbers the first one shifted, and rerunning on an already fixed line wraps it again.
- Python on Windows: `open()` defaults to cp1252 (replacements containing `§` silently fail to match) and `"w"`
  writes CRLF: use `encoding="utf-8", newline="\n"`. `str.replace` silently does nothing when the pattern is
  missing: `assert old in s` first, or use the Edit tool. Git Bash's `iconv` reports every file as invalid UTF-8;
  check with Python's strict `decode("utf-8")`.
- `python -I` drops the script's directory from `sys.path` and ignores `PYTHONIOENCODING` (print non-ASCII with
  `python -I -X utf8`); use it for scripts that read untrusted downloads, not for own analysis scripts.
  `xargs ... python -I -` leaves Python in the REPL, and so does `python -` with an empty heredoc (the Bash call hangs
  to its timeout); write the script to a file instead.
- `gh run list` returns 20 runs unless `--limit` says more: on an idle HEAD the nightly runs fill it and a red push run
  disappears (`main` was red unseen for three weeks). The same holds for `gh issue list` (30).
- GitHub CI: `tools/ci.sh` (it copes with runs not yet listed right after a push and with `--log-failed` printing
  nothing while a job runs). The Bash tool rejects `sleep N; cmd` waits; `tools/ci.sh --wait` in a background call.
  File issues with `tools/issue.sh new` (body on stdin): long `gh issue create` bodies with backticks and
  apostrophes break Bash quoting.
- Stopping a background job (TaskStop) can leave its children running (`timeout`, Unity); a second run then aborts
  with "another Unity instance is running with this project open". Find leftovers with
  `powershell -NoProfile -Command "Get-CimInstance Win32_Process"` filtered by command line and stop them by PID;
  never stop every `Unity.exe` (the owner may have an Editor open). Git Bash has no `setsid`.
- A background `cargo test` started before an edit compiles the old code; rerun after editing.
- Don't restore a file with `git checkout --` after a mutation check of a file you changed this session: it reverts
  to the commit and drops your uncommitted edits. Revert the mutation with the inverse edit.
- Renaming a field with `sed -E 's/\bname\b/new/'` across files also renames same-named fields of other types
  (`local_only` of drivers and of contact receivers): build right after and revert the hits the compiler names.
- `fuzz/` is its own workspace and the gate never builds it: a format API change that passes `cargo xtask ci` can still break the fuzz CI job. Run `cargo check --manifest-path fuzz/Cargo.toml --bins` after renaming or moving format types. A new dependency of `civbb-audio` or `civbb-client` also changes `fuzz/Cargo.lock`: run `cargo metadata --manifest-path fuzz/Cargo.toml` and commit it.
- Git Bash's `/tmp` is not a path Windows Python can open (`FileNotFoundError`): put scratch files under
  `scratch/` in the repo (ignored by git), never under `target/`: that is a link to `G:`, so every write there asks the owner. Git Bash has no `pgrep`; wait on a background job's own output (its log lines) instead.
- Running a downloaded third-party executable (Tracy's `tracy-capture.exe` from its GitHub release, #136) is
  denied by the auto-mode permission classifier. Hand checks that need such tools to the owner (`needs-user`, steps in
  the issue) instead of retrying.
- bevy_tasks: `TaskPool::scope` runs tasks on the calling thread too (n workers = n - 1 pool threads), and
  `ComputeTaskPool` & co. are process-wide `OnceLock`s that cannot be resized: build own `TaskPool`s to vary counts.
- `while let Some(x) = mutex.lock().unwrap().next() { body }` holds the guard for the whole body (temporaries in a
  `while let` scrutinee live to the end of the iteration): parallel workers ran serially (#140). Take through a
  closure or a `let` first.
- Removing a probe line with the Edit tool: an `old_string` that starts with the newline before the line, replaced
  by an empty string, joined the lines around it (`...;    assert!(`). Match the line with its own indentation and
  trailing newline, or restore the file with `git checkout --` when the probe was its only change.
- `if let (true, Some(x)) = (flag, opt.take())` runs `take()` whatever `flag` is: the tuple is built before the
  pattern is matched, so the option is emptied on frames where `flag` is false (a held menu button lost its
  release, #149). Test the flag first, or `opt.filter(|_| flag)` and clear it inside.
- `grep -r ... fuzz/` walks `fuzz/target` (gigabytes) and ran past the Bash timeout: search `fuzz/src` and
  `fuzz/fuzz_targets` only. The same with `.claude/`, which holds the worktrees with their build output: `git grep` looks at tracked files only.
- `mv` of a new directory under `crates/` failed with "Permission denied" (rust-analyzer holds it open). To commit
  one issue while the next one's crate already sits in the tree, `git add` the first issue's paths and stage
  regenerated shared files without the second crate's lines through `git update-index --cacheinfo
  100644,$(git hash-object -w <file>),<path>` (a lockfile from a run with the crate in `exclude`, a filtered
  `CODEMAP.md`).
- A `foo/tests.rs` module fails the gate's `unwrap()` rule, which looks for `#[cfg(test)]` in the same file: move code out of a file
  that is too long, not its tests (#246).
- Scripts that write files after a `cd`: chain with `&&` or use absolute paths. A failed `cd` in a sprint worker's shell wrote a
  `Cargo.toml` over the main checkout's; after a command moves to the background the next call starts there again (#224).
- Test programs are in `target/debug/build/<crate>/<hash>/out/`, not `target/debug/deps` (#258).
- `cargo test --test a --test b` stops after the first test program that fails: `--no-fail-fast` when checking that new tests fail on old
  code (#254).
- A `FORMAT_VERSION` bump changes `report-lean.json`: rerun its test with `CIVBB_BLESS=1` and check that only the version differs.
- Changing a `pub fn` of the client: its callers are also in `crates/pipeline/tests` (#269). Search all of `crates/` and `tools/`.
- Commit, then gate, then push: the gate remembers its tree only when nothing is uncommitted. Gating first makes the push hook run a second
  whole gate (#282).
- `cargo test -p <crate>` can fail with LNK1104 on a proc-macro DLL: it builds dependencies with other features than the workspace and
  rust-analyzer holds the file. `cargo nextest run --workspace -E 'package(<crate>)'` uses what the gate built (#283).
- On Windows a shared file lock keeps its own holder from writing too, and `DirEntry::metadata` may show old times while a file is open:
  write, then lock, and ask `symlink_metadata` (from Windows' documentation, #289).
- `gate > log; tail log` in a background call ends with `tail`'s status, so the notification says "exit code 0" for a red gate: keep the
  status (`rc=$?`) and end with `exit $rc` (#292).
- No `timeout` just above the gate's usual length around `cargo xtask ci`: the killed test is printed as a failure (exit code 143) and
  looks like a real one (#294).
- The 1,000-line rule covers test files too, and the gate says so only at its end: `wc -l` before the last gate; split a test file as
  `tests/<file>/<part>.rs` with `use super::*` (#299).
- `localhost` resolves to `::1` first on Windows, where a node listening on `0.0.0.0` isn't: tests that take an address use the IPv4 one (#194).
- `head -c 900 $f` with an empty `$f` reads stdin and hangs the Bash call until its timeout: quote it and check `[ -n "$f" ]` first (#390).
