# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

**#390 first (the owner, 2026-12-31):** record a desk session and play it again, so that nobody has to film the window. Begin with the ADR: which clock a replay runs on, chosen by measured drift.
Found already: all desk input goes through `Viewer::happens(Happened)`, called from the window at `view.rs:841` and for raw mouse movement at `view.rs:872`; a driven run feeds the same door with
`Stage::happens` (`view/drive.rs:77`). `Recorder` and the replay of a headset session are in `recording.rs`, a scenario's `headset` key in `play/scenario.rs`, and `main.rs:501` refuses `--record` without `--xr`.
Near 1,000 lines, so new code goes into files of its own: `play/expect.rs` (922), `main.rs` (899), `view.rs` (875).

**#174 next: fix body, elbows and tracked hands on the owner's recording.** The owner did all quests; `scratch/174/first-quests.jsonl` holds them, `scratch/174/replay.toml` shows
them from front and side in 4 s, and the last comment of #174 says what is sure (why the right hand doesn't grab, why nothing can be pressed) and what is a guess (the body
stands too far ahead). Compare before and after in the same replay; only then the owner goes in again with `scratch/174/quests.cmd` (build the release client first). The rest of the
recording, from 117 s on, is only looked at for the bench (`replay-late.toml`: seated, Taro stands through it). The owner's wish: the headset's own view in a replay, with menu, ray and dot (last comment
of #174). VR ran smoothly with the desktop window (ADR 0320) open; whether it shows the picture in a real session is not known. #389: a note never drawn.

**#381 goes on** (scripted runs of the client, the owner's wish). Built: `civbb-client play <scenario>` with fixed clock, steps, pictures and state log (ADR 0312), expectations and `cargo xtask play` (ADR 0316),
shots of the same moment from several cameras with an object mask (ADR 0314), a scenario's named cameras (ADR 0317). Scenarios so far: `eyes`, `crouch`. Next, each with a brief checked against the code:
1. `scratch/381/brief-2b.md`: small repairs from the review of part 2, `expect.rs` split (922 lines), the built-in animations for generated avatars (without them `crouch` shows no crouch).
2. `scratch/381/brief-3b2.md`: differences of two moments (which avatar, mesh and material changed), then `expect` on them. Beside 2b only if both keep to their files.
3. `scratch/381/brief-3c.md`: contact sheets, curves, videos; `play` deletes only files its earlier log names (until then `--out` must not point at a folder with pictures called `<digits>-<name>.png`).
4. Part 4, no brief yet: the other scenarios of the issue, the known bugs with `known = <issue>`, and what they cover leaves `docs/owner-checks.md`. Scenarios run without a node; network and voice are on the wall clock.

**GitHub CI was red on `38fc76ae`:** `scripts::a_held_key_moves_a_node` passed and its process then died with SIGABRT, on Linux only. Seen once; look whether the next code push repeats it (#334 has other
crashes on lavapipe).

After the next sprint look at what ADR 0321
brought: `python tools/session-stats.py --since <day>`, planners and reviewers together under $2.60 per issue, no planner over 150 k tokens.

**The owner's checks at the desk** (`docs/owner-checks.md`, part 1) wait for #381; don't ask the owner to go on with them by hand. The bugs they found, still open: #195 (read the pad's HID reports directly; its comment has the
measurements), #387 (Cokoro, Inuinu, KohzieBoi and Tessakuchan stand in a seat), #369, #370 with #374 (floor poses), #371 with #373 (one view yaw and eye per posture), #372, #375 to #379. If a check by hand is needed all the same: `view --show-keys`, with
`--data scratch/checks/data`. What scenarios can do of part 1 was done in session 106.

**Small, beside #381:** #385 (a GPU test crashes in NVIDIA's driver about once in 110 runs under load: one context instead of four, its comment says how; a red gate with `0xc0000005` in `xr::tests::the_depth_layers...` is this),
#386 (one script call over 20 ms of wall time stops a world's scripts for good, also in ordinary play; needs a decision). Then #337 part 2 (`scratch/337/outline.md`; part 1 is built, ADR 0307), #362
(`VRCObjectSync`: without it others see a held thing move only if a script syncs it; needs its design), #382 and #383 (what #351 and #349 left). #349, #351, #363 and #366 are closed.
Everything of session 105 is on `main`, so `slot.sh --merged` is safe for all worktrees.

The full review of 2026-12-23 is checked and filed: `docs/ai/reviews/2026-12-full-review.md` has the table. All its high findings
about hostile clients and avatars are fixed. The proving tests of the open ones are patches in `scratch/review/`.

**For the owner: #202**, the first meeting over the internet, now with the toy box: people make, take, hand over and wear things (#298, #299), and some of them change what one sees or lay an image over it (#300), and hands grab hair, tails and skirts (#261).
`cargo xtask pack` after a push writes the zip, its `README.txt` is the guide (ADR 0181). Wire 10 and format 41 are new: everybody needs the
same new zip, and packages built before have to be built again. Nothing else should be built on voice, eyes or the mirror before somebody has heard and seen them.

**#194 is built** (ADR 0277): the image `ghcr.io/yannikwirbs/civbb-node:wire-10`, compose file, Pelican egg, `docs/host-a-server.md`. GitHub runs and joins it on every push that
touches the node. Open until the owner has it running from the egg and a friend joins. A new `protocol::VERSION` needs the new tag in egg and compose file (a test says so).

**#109** (pose states), for a session of its own, not for workers: rendering each state from rest comes first (its last comment); Yumeka is red from
`VelocityX=1` on because the states stack. #110 is closed (ADR 0274: glass writes depth).
**#346 is closed**: a world's scripts share owners, synced fields and network events between players (ADRs 0297 to 0299). To be tried by the owner with two viewers and a world whose scripts sync (the test world has none that do).
#340's small things: delayed events (ADR 0300), `string.Equals`, Base64 and `GetComponent(typeof(T))` are built, #350 (casts between engine types) is closed. What the projects lack: `sh tools/script-lacks.sh VRCBilliards 60`, 5 s; billiards' rest is in #340's last comment.
**#351 is closed** (ADRs 0296, 0311): the client shows and plays what scripts change; the Unity test scene ran in it for 300 frames. Left (#382): three limits in ADR 0296 (a trigger with an
`Interact` can't be pressed, a mesh wanted by two objects shows once, meshes without a collider block), which wait for a real world that compiles.
3d ports `scratch/213/play/Game.cs` and `world/scene/Scene.cs`. Read ADRs 0276, 0278 to 0300 as needed. #343 is closed: Unity's *Export world* takes UdonSharp scripts along
(ADR 0292; never tried on a real UdonSharp project). An earlier comment of #340 names three silent
differences around `object`. The gate doesn't test the compiler: `dotnet test tools/script-compiler/tests` (30 to 70 s). #127 (events) needs the
script host first, #228 (VRAM budget) needs a number that asks for it. #242 waits for an avatar that needs it. #270, #260 and #238
are closed (ADRs 0261 to 0263): FX has VRChat's default mask, Unity has a menu entry that exports and compiles, and curves drive audio sources. A project without the SDK, with
all packages imported, is `scratch/217/nosdk` in the worktree `slot-b`; `scratch/217/export.sh` and `diff.py` export and compare (absolute paths).
`pipeline/tests/unity_dialect.rs` is at 954 of 1,000 lines: split it before the next test.
#300 is closed with all three parts (ADRs 0253, 0255, 0257). The effects' pass is still to be measured at headset resolution (no flag of the viewer switches it on).
#205 (loading) is closed: 13 avatars show in 0.7 s from a warm cache (ADR 0252).
#204 (safety) is closed with all its parts. `node/src/things.rs` is at 974 of 1,000 lines,
`client/src/island.rs` at 958: split them before adding there. #276 waits for somebody new to get from a link to a friend without a command line; uploading has its page now (#338, ADR 0273). Avatar fidelity: #270 (check first what runs without the SDK). #280 stays open for its median: gates on main with ADR 0238 so far 157, 69, 115,
98, 87, 126 (beside a parity run), 91, 95, 99, 59, 101, 148 (beside parity and two workers), 104, 130 and 96 s (these partly beside workers' builds) (before: 150 s); session 78: 67, 74 and 178 s (beside release builds); session 79: 158 s (beside a worker) and 176 s (beside parity); session 80: 200 s (beside a worker) and 58 s; session 81: 92 and 141 s (beside a worker, after a format change); session 84: 177, 222 and 159 s (beside workers, parity or release builds); session 90: 53 s (beside a worker); session 91: 119 and 207 s (beside three workers), 57 s (beside one); session 96: 148 and 219 s (beside two or three workers), 77 s; session 97: 184 s (beside two workers) and 147 s (beside one); session 98: 187 s (beside three) and 145 s (beside the compiler's tests). #61 (pipeline cache) has no number that asks for it.

#97 waits for a project from the owner, from 2026-12-29 (see Blockers).

`python tools/clean.py` (start and end of a sprint) freed 765 GB on `G:` on 2026-12-29: in the worktrees only dependencies are built now, so the first gate in each compiles our crates (328 s in `main`).
Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a worktree (a
cherry-pick with a code map conflict needs `--merged`). Warm: `slot-a`, `slot-b`, `slot-c` (the two `agent-*` ones are removed)
(all their work is on `main` as of session 105, so `--merged` is safe; it goes before the name). Run the gate and `tools/parity.sh` side by side, then compare every view, not the
summary only (`python scratch/cmp_parity.py <old run> <new run>`). Scratch files go into `scratch/` of the repo, never under `target/` (each write there asks the owner).

Two viewers on one PC: `civbb-node serve --listen 127.0.0.1:7777 --flight --cert <dir>/node.der`, then `civbb-client view <pkg> --key
<key>.pub --world --connect localhost:7777 --cert <dir>/node.der --cache <dir>/cache` (and `--avatar lean` for the second;
`--trackers 10` gives scripted motion, `--walk R,F,S` walks). After a change to what the node relays, run the load test alone
(`docs/load-test.md`; `--speakers N` adds voice). A change of the wire needs a new `protocol::VERSION`; the gate says so.

No performance work in Phase 1 without a number from the gate scene that asks for it (ADR 0150): 39 real avatars take
0.56 ms of CPU and 0.98 ms of GPU at headset resolution (#209, `view ... --offscreen 4128x2208 --frames N`).

## Now

- The hub has instance types, kick, ban, lock (ADR 0226), friends' presence (ADR 0228) and removes accounts from nodes (ADR 0223). The client's
  start screen signs in, opens, enters and leaves instances (ADR 0229); friends have their pages there (ADR 0239), and so has the choice of
  the avatar (ADR 0240); owners and moderators have theirs (ADR 0243). Update nodes together with the hub.
- M1.1 to M1.3 code done (#195 open in M1.3). M1.4 code done, waiting for the owner. M1.5 done.
- The December review (`docs/ai/reviews/2026-12-review.md`) reordered Phase 1: ADRs 0149 to 0151, issues #201 to #212.
- Direction (ADRs 0152, 0153): creators compile, the hub checks and signs; spikes #213 (UdonSharp, done, ADR 0276) and #214 (Quest) come
  before Phases 2 and 3 are split; in M1.8, #217, #97 and #109 come first. No VRChat SDK on our side, no
  new recordings from it (ADR 0155).
- After any change to materials, dynamics or the renderer: `tools/parity.sh --against <last run> <out dir>` (~1 min with
  a warm texture cache). The ADR 0084 table must not regress; Yumeka's rest worst view is 0.1178, 0.0022 under red.
  Last full run: `corpus/local/unity-ref/scores/s87-110-depth`. Blackbird's wings (states 14 to 16) are scored against `unity-ref/before-mask`, where its PhysBones ran (#107).

## Blockers and needs-user

**What the owner checks by hand is in `docs/owner-checks.md`,** with commands and a box each. New checks go there, not here; what is ticked goes out, and
notes under a box become issues. Begun on 2026-12-30; part 1 waits for #381.

- #202 (first meeting), #174 with #196, #197, #199 (headset) and #195 (PS5 pad) wait for those checks.
- #97 is blocked until the owner has a project with Modular Avatar or VRCFury (ask from 2026-12-29); ADR 0155 rules out our own SDK project. #207 waits for worn avatars.

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-12-31 (106): the owner asked for the checks again; done with scenarios on the real avatars, windows without mouse or keyboard, and Windows' level meter. Passed and taken out of `docs/owner-checks.md`: standing emotes but Clap (#151, #367), avatar sounds (#226), minimise (#247), loading (#205: 3.9 s cold, 1 to 2 s warm for seven avatars), VRM avatars (#251, #253). Four viewers joined a local node, one stayed in while minimised. Filed: #387 (avatars with an Action layer of their own stand in a seat). The friends' zip of d41d544 is in `target/pack/`. Not done: what needs the headset, the pad, a microphone, a friend, Unity or clicks in several windows.
- 2026-12-31 (107): with the owner, headset checks (#174): controllers and grabbing fine; body, elbows and tracked hands not. Built for finding out why: recorded headset sessions that scenarios play again, a board of quests in the headset (ADR 0319), and a window on the desktop beside the headset (ADR 0320). The owner did all 31 quests and is recorded; the causes for the hands are found, nothing is fixed yet. The OpenXR loader was missing beside `target/release`: copied from the zip. Filed: #389.
- 2026-12-31 (108): no issue; what filled the owner's usage limit, measured: not pictures (1.6 % since 12-28), but the sprints' planners (63 % of the last two sprints' cost), which read too much and lost their cache while they waited for their workers. ADR 0321: agents `sprint-reviewer` and `picture-reader`, smaller planners; `session-stats.py` had cache reads at twice their price. #390 filed (record a desk session).
