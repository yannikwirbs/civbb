# Lessons

General gotchas; read every session. Read a topic file before working in its area:

- `LESSONS-unity.md`: the Unity Editor, the exporter (`tools/unity-exporter`) or ground truth (`tools/unity-truth`).
- `LESSONS-render.md`: `civbb-render`, the viewer, parity renders, shaders or window captures.
- `LESSONS-textures.md`: atlasing, mips, KTX2 or the Basis Universal encoder.
- `LESSONS-parsers.md`: parsers of untrusted input, fuzz targets or native (`-sys`) dependencies.
- `LESSONS-anim.md`: `civbb-anim`, `civbb-dynamics`, constraints, muscles or their tests.
- `LESSONS-data.md`: Booth archives, Blender conversions, GLB files, meshes or goldens.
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
- A dependency that links a Linux system library (gilrs: libudev, cpal: alsa) breaks the Ubuntu jobs of `ci.yml` and `fuzz.yml`
  (fuzz builds `civbb-client` too) though the Windows gate passes: apt-install its `-dev` package in both.
- Removing a probe line with the Edit tool: an `old_string` that starts with the newline before the line, replaced
  by an empty string, joined the lines around it (`...;    assert!(`). Match the line with its own indentation and
  trailing newline, or restore the file with `git checkout --` when the probe was its only change.
- `if let (true, Some(x)) = (flag, opt.take())` runs `take()` whatever `flag` is: the tuple is built before the
  pattern is matched, so the option is emptied on frames where `flag` is false (a held menu button lost its
  release, #149). Test the flag first, or `opt.filter(|_| flag)` and clear it inside.
- OpenXR on this PC: SteamVR is the active runtime, no headset. With `CIVBB_OPENXR_LOADER` set to SteamVR's
  `bin/win64/openxr_loader.dll`, instance creation starts SteamVR and then either reports no headset after ~10 s or
  blocks ~65 s and fails with ERROR_RUNTIME_FAILURE: give such runs a timeout over 90 s. Without the variable the
  loader is not found and nothing starts (the gate's case).
- `openxr`'s `locate_views` (and space locations) fill an invalid orientation with the all-zero quaternion and an
  invalid position with zeros: check the state flags before using a pose (`Frames::views` returns `None` without
  ORIENTATION_VALID); a zero quaternion handed to `xrEndFrame` is XR_ERROR_POSE_INVALID.
- A bevy system with more than 7 parameters fails clippy's `too_many_arguments` under `-D warnings`: group related
  ones into a tuple parameter (`(world, rules): (Res<WorldMesh>, Res<WorldRules>)`) instead of an `allow`. A tuple of four `Option<Res..>`s trips `type_complexity`: spread them over the tuples, three at most.
- Tracking-space devices from the headset have the half turn of ADR 0124 in their rotation: a device rotation of
  identity is an OpenXR head facing +Z, backwards. Build test head poses in the play space (orientation identity =
  looking ahead, -Z), not from rest bone rotations, or heading-based logic (the VR body follow) turns the body.
- `Input::forward`/`right` are rewritten by the viewer each frame and sources (`Pad::apply`, `vr_system`) add onto
  them, clamped: a runtime test that steps many frames without resetting them accumulates the stick to full
  deflection on both axes.
- `vr_system` runs before `trackers_system` in `PosesIn`: values it derives from the calibration (`Player::vr`,
  `Input::height`, the stage ratio's use in room scale) see a calibration made this frame only on the next frame.
  Assert them after a second step.
- `grep -r ... fuzz/` walks `fuzz/target` (gigabytes) and ran past the Bash timeout: search `fuzz/src` and
  `fuzz/fuzz_targets` only.
- `render_thread::Message::Frame` carries a `Box<Snapshot>`: clippy's `large_enum_variant` (over 200 bytes) fires as
  soon as `Snapshot` grows by a few fields. Snapshots are boxed once and recycled (`Viewer::free`, `Handed`), so
  boxing costs no allocation per frame; keep new snapshot fields inside them, not in the message.
- `mv` of a new directory under `crates/` failed with "Permission denied" (rust-analyzer holds it open). To commit
  one issue while the next one's crate already sits in the tree, `git add` the first issue's paths and stage
  regenerated shared files without the second crate's lines through `git update-index --cacheinfo
  100644,$(git hash-object -w <file>),<path>` (a lockfile from a run with the crate in `exclude`, a filtered
  `CODEMAP.md`).
- Headset checks: on a Quest through SteamVR (ALVR or Link) the left Touch menu button opens SteamVR's dashboard and
  never reaches the app; the right one is the Quest's system button. Never bind an app action to either (ADR 0143).
  The `lean` avatar has capsule hands without fingers: use a built Unity export (e.g. Taro) to see hands and finger
  tracking. A running `civbb-client.exe` locks `target/release/civbb-client.exe`: a release rebuild then ends in
  "Access is denied (os error 5)" while `tail` still exits 0; close the viewer first.
- Cargo never removes old build output: `target/debug` reached 148 GB in two months. When the disk gets tight, check that
  no build runs and delete `target/debug` only (`scratch` and loose files in `target` are earlier sessions' notes).
- Slow builds with an idle CPU: look at each disk, not `PhysicalDisk(_Total)`, which averages it away
  (`Get-Counter '\PhysicalDisk(*)\% Idle Time'`). The repository's drive is a SATA SSD that parallel builds saturate at
  about 100 MB/s (2026-12-23: the same gate took 73 s alone, 330 and 578 s beside other builds).
- cpal does not convert the format of captured sound on WASAPI, unlike played sound. After a lost frame Opus can bring a
  pure gliding tone back several times too loud (#231; `Speaker` guards against it, a bare `Decoder` still does it): test loudness with a voice-like buzz, latency with a glide and
  normalised correlation. Run real-time tests eight at once before trusting them.
- `Status::Joined` does not mean that poses flow: the player first gets its place, about one round trip later and only
  with an island (ADR 0167). Tests wait for `Network::sent > 0` and measure walks from the player's place, not the origin.
- Two sprint branches can merge without a conflict and still not compile (both added a `place_system` to `frame.rs`, #218,
  #223): `cargo check` after the cherry-pick, before the gate.
- A menu list that changes while it is open shifts the controls under the pointer: fix it when it opens, and put controls that
  come and go last (#225).
- A new field of the protocol's `Pose` also needs `crates/node/benches/load.rs` and `fuzz/src/bin/seeds.rs`; `cargo test` builds
  neither. The field-bit bytes pinned at the end of `protocol/tests/golden.rs` move with it (#235).
- After `cargo update` the Windows gate says nothing about crates only Linux builds (winit's Wayland side: `ab_glyph`, `owned_ttf_parser`): a patch
  release there broke `ci` and `fuzz` on Ubuntu (#259). Compile such a pair in a scratch crate, and look at `tools/ci.sh` after the push.
- A `foo/tests.rs` module fails the gate's `unwrap()` rule, which looks for `#[cfg(test)]` in the same file: move code out of a file
  that is too long, not its tests (#246).
- `menu_system` already has `ResMut<Input>` through `voice::Controls` (`controls.input`): a second one compiles, but bevy panics at
  the first frame (B0002). A node forwards voices only to clients that have sent a pose: a test listener sends one first.
- Freeing 100 MB takes tens of milliseconds on Windows: drop packages off the frame thread (`package::free`, #249).
- Testing `.cmd` scripts from Git Bash: the Bash tool sets `NoDefaultCurrentDirectoryInExePath`, so `cmd //c x.cmd` isn't found: `unset`
  it first. `chcp` swallows redirected stdin and leaves later `set /p` empty: `chcp 65001 >nul <nul`. Feed answers from a file; a
  pipe loses all but the first. Windows' `tar.exe` crashed on file names with Japanese characters; `Compress-Archive` works (#257).
- Scripts that write files after a `cd`: chain with `&&` or use absolute paths. A failed `cd` in a sprint worker's shell wrote a
  `Cargo.toml` over the main checkout's; after a command moves to the background the next call starts there again (#224).
- The gate doesn't build the release notices: after adding a dependency run `cargo xtask pack`, which fails when a crate carries no
  licence text (`sonora-aec3`, #224).
- Test programs are in `target/debug/build/<crate>/<hash>/out/`, not `target/debug/deps` (#258).
- Coordinating a sprint: a `cd` into a worktree can move the whole session there. Integrate in that worktree (cherry-pick, gate), then
  `git -C <main> merge --ff-only` and `git -C <main> push`. While a client from `target/release` runs, `parity.sh` cannot rebuild it.
- Look into a worktree's `scratch/` before clearing it: sprint slots are reused, and it may hold an earlier worker's files (#237).
- `cargo test --test a --test b` stops after the first test program that fails: `--no-fail-fast` when checking that new tests fail on old
  code (#254).
- A new ADR changes `CODEMAP.md`: run `cargo xtask codemap` before the gate, or it fails at the end.
- A `FORMAT_VERSION` bump changes `report-lean.json`: rerun its test with `CIVBB_BLESS=1` and check that only the version differs.
- Changing a `pub fn` of the client: its callers are also in `crates/pipeline/tests` (#269). Search all of `crates/` and `tools/`.
