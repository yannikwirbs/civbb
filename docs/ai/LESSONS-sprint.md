# Lessons: coordinating sprints, disks and build folders

Read by the coordinator of a sprint.

- Cargo never removes old build output: the six build folders reached 885 GB in six days, on the owner's games drive. `python tools/clean.py`
  at the start and the end of every sprint, and in between when the disk gets tight and no build runs. It keeps dependencies, `scratch` and loose files in
  `target` (earlier sessions' notes).
- Slow builds with an idle CPU: look at each disk, not `PhysicalDisk(_Total)`, which averages it away
  (`Get-Counter '\PhysicalDisk(*)\% Idle Time'`). The repository's drive is a SATA SSD that parallel builds saturate at
  about 100 MB/s (2026-12-23: the same gate took 73 s alone, 330 and 578 s beside other builds).
- Two sprint branches can merge without a conflict and still not compile (both added a `place_system` to `frame.rs`, #218,
  #223): `cargo check` after the cherry-pick, before the gate.
- Coordinating a sprint: a `cd` into a worktree can move the whole session there. Integrate in that worktree (cherry-pick, gate), then
  `git -C <main> merge --ff-only` and `git -C <main> push`. While a client from `target/release` runs, `parity.sh` cannot rebuild it.
- Look into a worktree's `scratch/` before clearing it: sprint slots are reused, and it may hold an earlier worker's files (#237).
- A command that took hours, or a test ended by the time limit: look for sleep first (`Get-WinEvent`, provider Microsoft-Windows-Kernel-Power, id 42; ADR 0209).
- Read a worker's files with `git -C <worktree>` or absolute paths, never `cd <worktree> && ...`: it moved the coordinator there again (#275).
- A worker stopped by accident goes on after a SendMessage; tell it to look at `git status` and its last command first (session 66).
- The owner's 5-hour usage limit stops the coordinator and all workers at once, without a report (2026-12-26). Finished commits then wait on the
  `sprint/*` branches, and `slot.sh --merged` would throw them away: look at `git log main..sprint/<name>` first.
- Read the gate's result before `git push`: after a red one the push hook runs a second whole gate, 4 minutes beside three builds. Chain
  them with `&&` under `set -o pipefail` (#283).
- The first build of `civbb-pipeline`'s tests on a shared PC takes over 4 minutes: under a shorter `timeout` rustc is killed, which looks like
  a compile error. In the background, with a log (#296).
- Read for one issue, brief it, start its worker, and only then read for the next. Reviewing two finished branches and reading for three issues took 250 k tokens
  before a worker had started (session 70). Review large diffs by their design, state and glue; leave out tests, golden files and what the report covers.
- Briefs with places, signatures, a test to copy and the traps (about 110 lines) took two workers on Sonnet through three issues and a half without a failed try
  (session 71). Reading for them and for the next issues filled the coordinator's context to 250 k: read for a third issue only if a worker is to start on it.
- Git Bash's `tail -2` refuses two files ("option used in invalid context"), and in an `&&` chain nothing after it runs: `tail -n 2`, one file each (session 72).
- Whoever waits for a cherry-pick looks for its files, not for `#N` in the subject: a worker's subject may lack the number (session 72).
- Reading three issues before the second worker started filled the context to 263 k tokens, so it never started (session 73): choose the second issue from the
  queue's titles and STATUS.md, then read for that one only.
- A change of the wire also changes `docs/spec/protocol.md` (version and message tables): name it in the brief (#316).
- Look for an open issue before fixing a flaky test found in CI: #323 was filed already, but `issue.sh queue` lists only the current milestone (session 74).
- An ADR changes the code map too: `cargo xtask codemap` before the gate on a commit of docs (session 75).
- Two halves of one feature go to two workers at once when the ADR and the request between them are fixed first; afterwards the coordinator adds the test that runs both
  together: each worker had tested against its own picture of the other (#324, #325).
- Compare the load test with the commit before in the same minute, runs alternating: single runs of the same binary differ by 0.3 cores (session 75).
- Printing whole files while reading for the first brief (menus, start screen, their tests) took over 100 k tokens and left no room for a third worker: `grep -n` for
  the functions first, then ranges (session 76).
- `cargo nextest run --workspace --test <file>` builds only the test programs of that name with the gate's features; without `--test` every test program is linked first.
  Before reading for an issue of the performance kind, look for the number that asks for it (ADR 0150): #61 has none (session 77).
- A limit in metres per frame measures speed, not jumps: a brief that asks for "nothing jumps" says to play the clip in much finer steps (600 Hz) under a speed limit.
  Asked for the wrong way it cost a worker its three tries on a backflip (#151).
- The skill `update-config` prints Claude Code's whole settings schema, about 100 k tokens: change a hook in `.claude/settings.json` by hand (session 78).
- A brief that adds a field to a role or a control to a menu page names every test that builds or counts them (`grep` for the literal in all
  crates, `hub` too, and for loops over sector numbers, not only `press(`) (#300).
- An issue with new classes, a file rewriter, a test case and a comparison over 13 avatars is two briefs: its worker passed its context limit after
  reading and the first part (#217). Count what the brief asks for, not only whether the design is clear.
- Data questions first, in the coordinator's hands: a table of guids and a fit of sizes over the local avatars, both checked before the brief, turned the half of #217
  that had cost a handoff into eight minutes of a worker (session 81).
- Reading two issues for workers and one for oneself reached 250 k tokens before any was finished (session 82): the coordinator's own issue goes first, or is a small one.
- `civbb-client` without arguments opens the start screen and stays: ask for its usage with a wrong argument, not with none (session 82).
- A new field in the format also changes `docs/spec/schema/*.schema.json`: name `cargo xtask schema` in the brief (#332).
- Before briefing an issue that is weeks old, check whether what it asks is still needed: #200 wanted the node to read manifests, while whoever shows an
  avatar has it already (session 83).
- Two halves over a new message: the coordinator commits the wire, its spec and the client's copy of the node's table first; then neither worker waits, and the test over
  both halves passed at the first run (#261, session 84). Don't edit `main` while a gate runs there: that run is lost.
- Before planning an issue, grep the code for its number: #234 (third-party notices) was built already but for one line and nobody had said so in the issue (session 85).
- Run `cargo clippy -p <crate>` before the coordinator's own commit too: a style finding cost a whole gate (session 85).
- Try a rendering guess with one changed line and `tools/parity.sh` on the one avatar before building it properly; and look how the last ADR extended the format (a field left
  out at its default needs no new `FORMAT_VERSION`) before bumping it: that cost two stopped runs (session 87).
- A reference time from .NET needs `DOTNET_TieredCompilation=0`: 30 warm-up games were not enough, and the brief named a number six times too high until another worker noticed (#213, session 88).
- Linux-only code of a crate can be tried from here without a Linux toolchain: a scratch crate that takes the file by `#[path]`, target `x86_64-unknown-linux-musl` (installed) with
  `rust-lld` as linker, run in WSL's Ubuntu; its clippy too, which the gate on Windows never runs (`scratch/290`, #290, session 88).
- Calls sent side by side share one shell: a `cd` in the first moves the others. Every call starts with `cd` to the main checkout or uses absolute paths (session 88).
- A port of 1,400 lines with new memory management, tests and docs is two briefs: the first worker wrote the code and ran out of context before its first test, the second
  wrote the tests and found no miscompile (#340, session 89). Also tell the first one to commit before it runs out.
- Facts about other people's programs (Pelican's egg format, how Wings starts a container) come from their source with `gh api repos/<owner>/<repo>/contents/<path>`, put into the
  brief as facts: the image worked at its first run on GitHub (#194, session 89).
- A branch that waited while others merged: rebase it in its worktree (`git rebase main`; the code map conflicts in nearly every commit: `git checkout --ours`, `cargo xtask codemap`, add, continue)
  and look that `git status` is clean before `merge.sh` (session 89).
- Many searches over the same files go side by side in one call (`grep ... > out/N &`, then `wait`): forty in a row took minutes (session 90).
- What Unity's Mono computes needs no Editor: `Editor/Data/MonoBleedingEdge/bin/mono.exe` runs a program that its own `lib/mono/4.5/mcs.exe` compiled, with `MONO_PATH` on
  `lib/mono/unityjit-win32`; 600,000 cases in seconds (`scratch/340/table.cs`, session 90).
- Reading a compiler of 2,000 lines and the client's frame for two briefs filled the coordinator to 255 k tokens: the next briefs in the same code were written then, before the context was gone, as
  files for the next session (session 90).
- A brief with four language features and their tests is two: the worker on text passed 120 k tokens in the second of its four steps, though every place was named (#340, session 91).
- `tools/merge.sh` leaves out a worker's commit whose subject `main` has already: the message for waiting docs must differ from every subject on the branch, or that commit is missing without a word (session 91).
- An issue that builds on a finished but unmerged one can start at once: a spare worktree, `slot.sh`, then `git reset --hard sprint/<the finished one>`; `merge.sh` leaves out the commits that `main` has by then (session 91).
- Reading the code that a prepared brief changes before starting its worker paid off: it showed a simpler layout (statics as one heap object) and an error (all arrays of one element size shared a type), and the worker had no failed try (#340, session 92).
- A test that needs a menu's glyphs needs a player with an avatar and `View::First`: without them no label and no camera (#344, session 92).
- Two halves over a new interface ran at once and merged at the first try because the coordinator fixed the ADR with its number table and the whole `api.txt` first, and both committed that same file (#340, session 94).
- Reading for four issues took the coordinator to 255 k tokens with three workers started: the fourth got its brief as a file for the next session (session 94).
- One worker's extension keys, spelled out in a contract that both briefs contain, let a Unity half and a Rust half run at once; the first run of the whole chain passed (#351, session 95).
- After three briefs and the reading for a fourth the coordinator was at 250 k tokens before the first report came: design ahead for one issue, not for two (session 95).
- A brief that builds on an ADR names the odd cases of that ADR: mine for #351 said "a mesh is drawn at its own object while that shows it" and forgot that ADR 0294 hangs a mesh only scripts name from a
  spare node, so no script could ever have shown one. Found in the review of the diff, not by the worker's tests, which had the same gap (session 96).
- Four briefs, their reading and two merges are what one coordinator holds: whole files of the client (`island.rs`, `sources.rs`, `gpu.rs`'s sync) cost 60 k tokens where a range would have done (session 96).
- Reading the code before handing out a prepared brief found a gap again: "collect the changes of owner where they are made" would have missed the master leaving; comparing with what was told covers every cause (session 97).
- The gate of a commit made after it started counts for nothing at the push: commit first, then `cargo xtask ci`, and let one gate cover the coordinator's commits and the next merge (session 97).
- Two briefs, an ADR with its wire and the reading for three more briefs took the coordinator to 255 k tokens before a third worker had started: hand out the first ready brief before reading for the next (session 97).
- Reviewing a prepared brief against the code found a gap for the third time (who changes the module leaves the world without a `PlayerLeft`): do it every time, before the worker starts. Splitting off the half that is one pure table and a few messages, and
  writing that oneself while the workers run, cost less than a brief (session 98).
- Two commits of the coordinator, two briefs and the draft of a third fit; reviewing four branches after that took the context past 250 k tokens: hand out what is ready, then stop reading (session 98).
- A red test in a gate beside builds: read the assertion, then `cargo nextest run --workspace --stress-count 25 -E 'test(=<name>)'`, each test in a process of its own at the same time; two in one run took 5 minutes (session 98).
- A mutation check that a brief asks for has to be able to fail: mine for #349 broke a file that both sides of the comparison compile. Name the test that would go red, not only the line to take out (session 100).
- Code spelled out in a brief gets copied as it is: the planner measures its cost too, not only its results. A search through 86 ranges for every letter was right for all letters and 13 times too slow for Cyrillic (#359).
- Planners that review found a defect in five of nine branches, three of them put there by their own briefs. When worker and reviewer contradict each other, ask for the one place in the code that decides it: each was half right about what names a module to the node (#363, session 100).
- A question to the worker about a deviation that sounds harmless costs a few lines: an exempted array creation would have made the collector follow handles as addresses (#340, session 100).
- A branch whose first commits are on `main` under other hashes: `git rebase --onto main <last of those>`. `REBASE_HEAD` stays after a rebase, so don't wait for it to go; look for `rebase-merge` in the git directory (session 100).
- Seven briefs, nine branches and all merges fitted into one coordinator that opened no code; the usage limit ended the sprint, at three workers and two planners after two hours (session 100).
- A branch built on another sprint branch: `git rebase --onto main <that branch's last commit>` before merging, or its changes conflict with themselves (#381).
- A finished branch is kept with `git branch sprint/<issue> <commit>`: `merge.sh <issue>` takes it from there, and its worktree serves the next worker at once (session 105).
- A flaky test that turns two gates red costs more than its fix: a planner found the cause of #352 by reading in 7 minutes. Don't run the gate again, take the fix onto `main` first (session 105).
- A branch that carries commits main already has under other hashes: `git merge --squash` onto main gives one round of conflicts, picking them one by one gave four (#381).
- A `cd` into a worktree in one single call moved the session there again: `git -C` and absolute paths, also for a quick test run (session 105).
- Builds or tests many times slower than usual with idle disks: look at the load per core. Windows keeps processes without a visible window on the four efficiency cores (power throttling); a gate took 28 minutes
  and four tests timed out. `tools/unthrottle.py`, run by the holder that keeps the PC awake, opts ours out and puts builds below normal priority (ADR 0326): look whether a holder runs.
- `slot.sh` can fail with "robocopy 9" while a build in `main` holds files open: run the same robocopy again (31 of 21,710 files were missing), then the worktree is good (session 110).
- Planners write new ADRs into `scratch/<issue>/`, not into `docs/adr/`: a file that appears there while a merge gate runs on `main` turns it red (code map stale). A brief names the ADR list's line and an owner check per issue
  (session 110).
- `civbb build` of a big avatar took 17 GB of the owner's RAM (#395): a brief that packs avatars says how many, one at a time, and with a guard on free memory (`scratch/s110/guard.ps1`).
- A guard's start limit that the PC never reaches means no measurement: 20 GB free never came, 13 GB with a stop under 4 did. Report a run the guard stopped as "at least", never as a peak (#395, session 110).
- A tool that writes and clears a folder the user names: the brief asks what happens to a user's own file under the same name; the reviewer found `play` deleting one (#381, session 110).
- The owner playing at 100 % CPU beside three builds: gates went red four times on tests that pass alone (#385, #409, #410, #412). Look at the load first; then two builders at most, and no new one while a gate runs (session 112).
- `merge.sh` stops with "nothing that main lacks" when a red gate left the commits on `main`: run `cargo xtask ci && git push` yourself (session 112).
- A branch that waited: rebase it in its worktree with a loop that takes ours for CODEMAP.md and both sides for lists and lessons, and stops at every other file. The coordinator's lessons go into a file no worker touches, or they conflict (session 112).
- A worker out of turns may be finished: look at `git log` and `git status` of its worktree before planning anew (session 112).
