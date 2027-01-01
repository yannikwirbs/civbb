# Lessons: method

Read before writing a test meant to catch a bug, refactoring behind a pin, measuring or benchmarking, or starting a
run that takes minutes.

- Mutation-check equivalence tests, and make the mutated case reachable: a parameter driver that only fires on
  frame 1 (when every layer starts in its default state anyway) could not show a driver-timing bug.
- Before calling a test a check, make each case one the code under test could fail: a freeze test whose source
  never moved while frozen passed with freezing switched off. Mutate the branch and see the test fail.
- Goldens of floats: compare the serialised text, not re-parsed `serde_json::Value`s (without the `float_roundtrip`
  feature parsing is off by an ULP, so a freshly blessed golden "differs").
- Before/after binaries: `git worktree add --detach <scratchpad>/wt HEAD`, build there with
  `--target-dir <scratchpad>/wt-target`, then `git worktree remove --force` it. Piping `civbb build` into `head`
  makes it panic with "failed printing to stdout"; harmless.
- Behaviour pins for refactors: a standalone scratch crate in the scratchpad with path dependencies on the repo's
  crates (plus a copy pointing at a `git worktree` of the start commit for the baseline) stays out of git, the code
  map and `xtask ci`. Compare with `cmp` and a line count, never by counting `diff` lines: a harness whose setup
  panics under a silenced panic hook writes an empty file that "has no differing lines". Mutation-check the pin.
- After splitting a file, `cargo fix --allow-dirty -p <crate> --lib --tests` prunes the copied imports; it changes
  nothing while any compile error remains. Clippy may flag moved code it ignored inside a very long function
  (`manual_is_multiple_of` on 2026-11-24).
- Splitting uncommitted work into two commits: copy the files to the scratchpad first, revert one change with the
  Edit tool (Python replacements miss text that `cargo fmt` has reformatted), commit, then copy the files back.
- Benchmarks: `cargo run` defaults to debug; numbers only mean something from `--release` (the report's `profile`
  field says which). Don't benchmark while compiling: run timing batches alone (background them and wait).
- One-worker timings on the hybrid i5-12600K land on a P- or an E-core at random (up to 1.8x apart, a thread can
  migrate mid-run): pin them (`cmd //c "start /affinity 4 /wait /b <exe> ..."` from Git Bash, logical CPU 2 is a
  P-core; `taskset -c 2` on Linux) and run twice before believing a before/after difference (#103).
- A throwaway study that runs for minutes: check it uses more than one core (CPU seconds against wall time) and that
  its filters still apply after edits; a variant list that stopped honouring `STUDY_VARIANTS` ran full encodes per
  file and looked like a leak. Pipe long output through `grep --line-buffered` or progress stays invisible.
- Long measurement runs (the 2026-11-05 session took 202 min, about 60 of them avoidable): before starting a
  corpus-wide run, (1) run it on the smallest input first and on one real avatar, (2) after a minute check CPU
  seconds against wall time and committed memory, (3) drop variants the one-avatar run already rules out, (4) run
  one variant when only images or one property are needed, and (5) never end the turn just to wait: do the next
  independent work meanwhile.
- Before fitting an engine's behaviour from its outputs, read its own state and constants by reflection (field names
  from an `ApiProbe` run, then values): the SDK's per-bone `prevVelocity`, its `COLLISION_FRICTION`, Unity's
  `Avatar.GetAxisLength` and `humanDescription.skeleton` each turned an hour of ill-conditioned fitting into one
  clean regression (2026-11-23: #83, #84, #95, #96).
- Measuring Claude Code itself: `claude -p "..." --model haiku --output-format json --no-session-persistence` gives
  the usage of a throwaway session (first-call context = input + cache read + cache write). Without a transcript
  (`--no-session-persistence`) hooks that read `transcript_path` see nothing; `-p` needs `--allowedTools` for Bash.
- `tools/parity.sh --against` compares only the rest state's view means. To prove "equal in every state", compare
  every state's view means and the red count in both runs' `parity.json` (a short Python loop over the score dirs).
- A round trip (raise, then lower) cannot catch a raise that leaves a value unchanged when the lowering accepts both
  forms (native `platform/` names lowered as-is): also assert on the raised text itself.
- Waiting on a build log with `until grep -q 'error' ...`: `civbb build`'s lod line contains `error [...]` and ends
  the wait early. Match anchored, specific lines (`^stage seconds|^civbb:`).
- A change of the format types' serde shapes reaches far beyond the format crate: Unity dialect 1, anim and dynamics
  recordings, goldens and the corpus writer all parse or write that JSON. Before such a change, grep for
  `serde_json::from_` of format types across every crate's tests, and capture a serde-independent pin (`{:?}` of the
  imports) to compare after, so goldens can be re-blessed with evidence.
- A claim in STATUS or a comment that "order matters" (or any invariant) is a hypothesis: a mutation check showed
  the contact pass is order-free (max over senders), which removed code #134 was about to add. Mutate before
  building on such a claim.
- Finding heap allocations (#135): a counting `#[global_allocator]` in its own test file, with a thread-local count
  (other test threads allocate too). To locate them, let the allocator print `Backtrace::force_capture()` filtered to
  `civbb` frames for one step, behind a thread-local reentrancy guard (the backtrace allocates); `sort | uniq -c`
  over the output names the hot spots in one run. Remove the tracing before committing.
- Parallel step slower than CPU / workers (#140): record each worker's start offset and items taken per step, sorted
  and averaged over 600 steps. It shows at once whether threads start late or the work is unbalanced. To tell
  executor wake chains from OS wake latency, rerun with an idle-priority busy loop on every core
  (`cmd //c "start /low /b spin.exe 16 40"`, a scratch program that exits by itself): if prompt starts jump, the OS
  is the cause. Vsync-paced viewer and back-to-back bench differ exactly here; measure both.
- A timing run of the viewer must print its draw counts: the VR player is the grid's front copy facing +Z, away
  from the other copies, so a headset at identity orientation saw 4 of 100 avatars and the first latency numbers
  (#167) measured an empty view. Turn the head round (quaternion y = 1) to face the crowd.
- Pointer tests through the lean avatar's menu don't catch a mirrored axis: with one page and two toggles, sector 0
  is the whole ring or its right half, which maps onto itself when y is flipped (#170). Check positions with an
  off-centre round trip (pixel to world to pixel) as well as through sectors.
- A/B frame times of two runtimes stepped in turn after a pacing sleep: the one stepped first pays for waking the
  core (0.037 against 0.009 ms medians for identical work, #183). Alternate which goes first each frame.
- A test that mixes simulated steps with wall-clock parts (network, jitter buffer) must step by the elapsed time. With a
  fixed `DT` and a short sleep it ran four times too fast: it failed alone and passed only when the gate's load slowed
  it. Run a new timing test alone and under load.
- cargo-fuzz turns on debug assertions through RUSTFLAGS; a profile override `overflow-checks = false` alone changes
  nothing (cargo passes the flag only when the profile has `debug-assertions = true`). Replay the crash inputs.
- Tokio's timers fire on a 15.6 ms grid on an idle Windows PC: a test or load generator that must send at 30 Hz paces
  itself with `std::thread::sleep` on a thread of its own (multi-thread runtime), and code under test counts time by the
  clock, not by timer ticks.
- A test that counts acknowledgements breaks when they are batched, and its upper bounds become empty: count the node's
  drops (`Node::dropped`) instead.
- Tests that pace many clients with `std::thread::sleep` (Tokio's timer is too coarse on Windows) need
  `#[tokio::test(flavor = "multi_thread")]`: on one thread the sleep also stops the clients' QUIC tasks, and everything goes
  out at the end. Messages of different connections arrive in any order under load: make the expected result independent
  of who comes first, and run the test binary eight times at once before trusting it (#221).
- A test that compares what a codec or another chaotic process gives must not sit near its threshold: Linux rounds
  differently and `lost_packets_do_not_move_the_voice` failed there only (24 of 33 for 27, limit 26.4). Try a dozen inputs
  scaled by 1 + n * 1e-5 here before trusting it, and check only where the process has settled.
- A test that sends at a fixed pace and counts what arrives must not assume the pace was kept: with 32 busy threads a 3 s
  sending loop took 6 s, and a correct 15 Hz stream gave 82 poses for 45 (#232). Record when each message was sent. Upper
  bound: elapsed time x rate + 2; lower bound: a share of the periods in which something was sent. To reproduce such
  failures in seconds, run 8 copies of the test binary beside a small program with 32 to 64 busy threads that ends by itself.
- During a sprint the gate shares the PC with the workers' builds: when real-time tests fail in bulk, look at the CPU load
  before blaming the change, and announce load tests.
- Real-time tests on a loaded PC (#233): threads that stand in for devices, lines or other PCs run time-critical
  (`client/tests/overload.rs`, `stand_in`; the node's tests use a high-priority process), not in the audio class: on a PC without idle time
  Windows holds a process's audio-class threads back for seconds if they use more than a little time (#286). The code under test
  keeps the priority it ships with, or its own defects are hidden. Start them 1 s ahead: a new thread took up to 0.4 s to run first.
- Windows admits 32 threads per process to the "Pro Audio" class and about 128 on the whole PC. It refuses the rest, and
  `prioritise()` does not report that; give test runtimes two workers.
- A test that stamps voice or poses with its schedule instead of the clock goes unheard once it lags 1 s: the node drops them
  as `stale` (ADR 0171). Print `Node::dropped()` when a test hears nothing at all.
- When comparing levels of a sound whose pitch moves, take windows at the same phase of it, or 2 dB of difference is the
  sound itself (#223).
- Looking for clicks in decoded Opus: its noise bends a pure tone more sharply than the tone itself. Compare with the same
  tone out of the codec with nothing happening to it, not with the source (#226).
- A gain ramp set before a source's first samples are queued is over before they sound, so the sound still starts with a
  step. Start at gain 0 and raise it once something was pushed (#226).
- Opus' DTX takes a steady buzz for noise and stops sending it: test voice with a gliding pitch, about
  three glides a second (#236, #225).
- nextest's `--no-capture` runs tests one after another; `--success-output final` shows output and keeps them parallel.
- After seconds of loss a QUIC sender with a full congestion window sends only probes, at doubling intervals: silence after a
  stall may be the sender's, not the receiver's (#236).
- Windows' `SpeechSynthesizer.VisemeReached` gives timed visemes for judging lip sync; with 48 kHz output its `AudioPosition`
  was 3 times too large (#225).
- quinn sends nothing while its congestion window is full and datagrams wait, not even acknowledgements. An acknowledgement of a
  packet from before a stall counts as a round trip of seconds and delays the next probe by seconds (#240).
- A quinn `Controller`'s `on_sent` comes once per batch, after the window was checked for each packet in it: an "unlimited"
  window for one packet lets a whole batch through (#240).
- quinn's default connection ids have only 24 random bits, and `retry()` does not check a new one against those in use: the joiner's packets then
  go to another connection, which drops them. A handshake that ends in INVALID_TOKEN after about 15 s had its packets dropped until the retry token
  ran out; quinn's debug log says "discarding unexpected Initial packet". The node uses `RandomConnectionIdGenerator` (#366).
- A real-time test that fails on a loaded PC: `unless_overloaded` (`client/tests/overload.rs`) repeats it, twice at most, only if the PC had no
  idle time left, and never passes it for that. Don't loosen what it asserts (#286).
- `grep pattern $F` with an empty `$F` waits for stdin until the Bash timeout: quote it and check it first.
- On a pure tone Opus never recovers from a loss: the error can hide for over 4 s and break out again. Look at the 5 s after a
  loss, not the next frames. A fresh decoder that joins a tone midway does the same without any loss, so a lossless decode is
  no reference there; compare with the source (#231).
- A new voice's guard (ADR 0176) is unsettled for its first 5 s: tests of a loss must place it later (#231).
- A test client on bare quinn sends no pings: once a fix silences the node, it times out after 10 s and looks thrown out. Give
  it `keep_alive_interval`, and put a timeout around its reads, or it then waits for ever (#244).
- Don't edit files while the gate runs in the background: its result then belongs to no tree, and it has to run again (#252). A run
  that takes an hour with little CPU time in its processes was a sleeping PC, not a hang.
- RNNoise passes a generated voice if formants glide, pitch moves and there are pauses (`crates/audio/tests/made`); steady tones it
  removes, so tests with tones need the processing off (#224).
- One NaN stays in AEC3's filters for ever, and digital silence makes `nnnoiseless` 0.5.2 seven times slower (denormals); `Processor`
  handles both. Opening another output leaves a hole of 26 to 131 ms, too close to jitter to detect by time: count opened devices (#224).
- A `Voice` in a test needs its mixer rendered in real time: with the mixer dropped nothing drains, and `speaking()` never says that
  anyone talks (#203).
- The lean avatar has no muscle frames, so `defaults::apply` does nothing to it: derive them as the importers do
  (`civbb_anim::frames::derive`) (#258).
- Speeds from per-frame positions: a median of a few frames removes teleports and late frames of any size without a threshold;
  low-pass after it (#237). A linear walk can't test a jitter buffer, interpolation and extrapolation are exact on it: add a sway.
- A race too rare to repeat in the test that met it: find the smallest part that can cause it and give that many more of what
  races (60 clients instead of 2 showed a closing node's leaves in 1 of 9 runs), then count failures before and after the fix (#203).
- A reference made from our own hand-off proves nothing about what we handed over: Unity "showed" Cokoro's monitor on because our
  `rig` had rounded its default up (#269). Look in `rig.json` before believing a regression, or a match.
- Never try another linker or `RUSTFLAGS` in the usual `target/`: cargo relinks the macro libraries, which a running rust-analyzer holds
  open (`permission denied`, `LNK1104`), and then the normal build fails too. Use an own `--target-dir`. Repair: rename the named
  `.dll` files under `target/debug/build` (Windows allows that for loaded ones) and build again (#280).
- `cargo test --workspace --no-run --timings` shows why a build is slow: compare the sum of its units with the longest chain (#280).
- `import` removes duplicate warnings: a test with two equal materials sees each line once (#288).
- A gate started with `&` inside a Bash call dies with that call: use `run_in_background` (#297).
- Busy threads do not stand for a build: 32 of them left the stall tests alone, two `cargo test --no-run` into empty target directories broke
  them in every run (#286).
- `tasklist` and every other process start take up to a minute beside two full builds: keep them out of loops that measure (#286).
- A test for lost updates between writers has each writer change something else every round. With the same key every round the next write
  repairs the loss, and the test passes without the lock (#306).
- A script that breaks a check and restores the file in `finally` must not run under `timeout`: the kill skips the restore and leaves the source broken. Run it
  in the background, and compare with `git diff` afterwards (#324).
- A C# `switch` expression with int and double arms gives double for all of them: cast one arm to `object` when boxing Wasm values (#340).
- The script compiler's .NET tests run on .NET 6, which prints floats unlike Unity's Mono: compare the text of floats only with the tables, or use values whose text is the same on both (#340).
- Script compiler: `==` on a library class without an operator reaches it as a comparison of two `object`s, with a conversion on each side: look under the conversions for the type (#340).
- Script compiler tests: one test compiles all of `tests/scripts/*.cs` together, so class names must differ between the cases (#340).
- A case of the script compiler's tests plays 5 frames and the collector starts at 256 KB: a test about collection must allocate more than that itself, or it tests nothing (#340).
- Script compiler tests: the comparison with .NET proves only what a case triggers. Take each new call out once and see a case fail; what changes from outside the scripts, the test's loop has to change (#340).
- Script compiler tests: .NET and the module run the same `library/extern/*.cs` (only `Host.cs` differs), so a mistake there is on both sides and the comparison stays green. What a library member asks of the host needs an assertion of its own on `Scene.Trace`, and a new import that changes something has to be in the filter of `Scene.Call`, or it leaves no trace (#349).
- A new kind, property or import of the script host: the tests have the next free number written in as "does not exist" (`tests/components.rs`, the odd values of `tests/generate.rs`), so grep for it before adding one (#349).
- The script compiler's tests run a module with 2,000,000,000 fuel per call, the host with 4,000,000 per `update`: a library function can pass every test and still stop a world's scripts for good. For a function that loops over text or arrays, measure the fuel of 1,000 elements (`Store.Fuel` after the call in `ModuleRun`) (#359).
- The script compiler's tests run .NET with `InvariantGlobalization`: `CurrentCulture...` comparisons there are ordinal and `ToLower` is the invariant one, so they show nothing about what culture does in Unity (#359).
- A test that waits for another thread's answer needs that thread to be slow, not the main loop: with a quick script and a slowed viewer the answer is always there in time, and the test stayed green without the wait (#381).
- "Same run, same result" needs the limits checked too: a limit by wall time inside a library (the script host's 20 ms) decides differently on a slow PC, fuel does not. CI logs say it: look for "not loaded" or "out of time" before suspecting threads (#381).
- Targets from a prototype that lacks one of the rules are measured again with all rules on before they become acceptance. "Elbow over the line from shoulder to hand" misleads for low hands: ask also whether
  the elbow is above the shoulder (#174).
- Which run of a test died with `0xc0000005`: count the sets of `pCreateInfos[8..11]` warnings in its log, one per run (#385).
- A wasmtime epoch deadline is seen only at function entry, loop back-edges and before bulk operations: a test of a time limit needs a check after the slow part, and has to be late by a wide factor on a fast, idle PC.
  Run it about 30 times and look at the spread, not at one pass (#386).
- A test of a waiting primitive covers "the next one that fits starts at once" too, not only order and limit (#395).
- Before `known = <issue>` in a scenario, check that it plays the clip or code the issue names, not only the same symptom: `orbit` stood in `civbb/walk/still` while #377 blamed `Kind::Idle`, so that fix would not have turned it red (#381).
- A picture check needs a counter-run without the feature, and again when the eye's place changes: `mirror` in first person passes with a blank mirror once crouching lowers the eye (#381, #373).
- A limit that changes its unit (things to rays, #402) needs a test that hidden candidates can't starve a visible one; a bound computed from untrusted data can be inf itself, and `inf <= inf` holds (#370).
- A loop-versus-index test must not build its reference through the code under test: the filter of what stands was shared, and a mutation passed (#407).
- A rule copied from another place needs a test for every branch of the original, not only for its main case (`mask_fx` and the importer's FX masks, twice, #405).
- A check that compares first-person pictures proves nothing about what is in them once the eye itself moves: use a still camera that sees only the thing meant, and empty the feature once to see it turn red (#373).
- A lazy value that becomes "only if known" needs every place that makes the object checked, the scenario player too; a test helper that measures by itself hides the missing call (#373).
- nextest counts `threads-required` against a test group's `max-threads`: a group of 4 tests with 3 threads each needs `max-threads = 12`, else they run one at a time (#385).
- Restoring a file with `mv` of a `cp` backup keeps the older time, so cargo doesn't rebuild: `touch` it (#409).
- Tests that make a Vulkan device: follow the callers of `view::drive`, `play::run::play` and `run_watched`, not only the word `headless` (#385).
