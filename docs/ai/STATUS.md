# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

**The next sprint implements #381** (the owner's wish, 2026-12-31): `civbb-client play <scenario>`, scripted runs inside the client with cameras, pictures, a state log and expectations, so that sessions check
by themselves. Its four parts are in the issue under "Order". Part 1 (runner, simulated clock, movement, screenshots, state log, the eyes as first scenario, the ADR for both formats) comes first and alone, since the others build on it;
then part 2 (expectations, `cargo xtask play`) and part 3 (cameras, differences, object mask, video) can run at once; part 4 (the other scenarios) last. Beside part 1 there is room for #366 and #351 part 3b (below): neither touches the runner.
Start from `view::run_watched`, not from input sent to a window: that was tried on 2026-12-31 and needs the focus.

**The owner's checks at the desk** (`docs/owner-checks.md`, part 1) wait for #381; don't ask the owner to go on with them by hand. The bugs they found so far, for after it: #195 (read the pad's HID reports directly; its comment has the
measurements), #367 (emotes ignored for 8 s), #368, #369, #370 with #374 (floor poses), #371 with #373 (one view yaw and eye per posture), #372, #375 to #380. If a check by hand is needed all the same: `view --show-keys`, with
`--data scratch/checks/data`, because the owner's own `settings.json` has the avatar at its smallest size (#380). `cargo xtask pack` (part 2's zip) is not done.

**#366, a real bug in the node** (two connections can get the same id; a player then joins 11 s late): `scratch/366/brief.md`, small. Then, each with a brief that is checked against the code:
the rest of #349 (`scratch/349/brief-hold-share.md` from §2 on: a remote control in the test world, the exporter's lines, left-over tests); the rest of #363 (a world whose only script is an unsynced lift isn't named to the node: its last
comment, `scratch/363/unshared-module.patch`, ADR 0312 is free); #351 part 3b, the client's half of material values (ADR 0311, `scratch/351/brief-materials-b.md`). After those: #337 part 2 (`scratch/337/outline.md`; part 1 is built, ADR 0307) and #362
(`VRCObjectSync`: without it others see a held thing move only if a script syncs it; needs its design). #366, #351 3b and the rest of #349 can run at once.
Everything of session 100 is on `main`, so `slot.sh --merged` is safe for all worktrees.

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
**#351 part 2 is built** (ADR 0296): the client shows and plays what scripts change; the Unity test scene ran in it for 300 frames. Left: part 3b (see Next); and three limits in the ADR (a trigger with an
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
#204 (safety) is closed with all its parts. `client/src/view.rs` is at 956 of 1,000 lines, `node/src/things.rs`
at 974, `client/src/island.rs` at 944: split them before adding there. Two tests fail now and then beside builds: #354 (a real race in the hub, small) and #355. #276 waits for somebody new to get from a link to a friend without a command line; uploading has its page now (#338, ADR 0273). Avatar fidelity: #270 (check first what runs without the SDK). #280 stays open for its median: gates on main with ADR 0238 so far 157, 69, 115,
98, 87, 126 (beside a parity run), 91, 95, 99, 59, 101, 148 (beside parity and two workers), 104, 130 and 96 s (these partly beside workers' builds) (before: 150 s); session 78: 67, 74 and 178 s (beside release builds); session 79: 158 s (beside a worker) and 176 s (beside parity); session 80: 200 s (beside a worker) and 58 s; session 81: 92 and 141 s (beside a worker, after a format change); session 84: 177, 222 and 159 s (beside workers, parity or release builds); session 90: 53 s (beside a worker); session 91: 119 and 207 s (beside three workers), 57 s (beside one); session 96: 148 and 219 s (beside two or three workers), 77 s; session 97: 184 s (beside two workers) and 147 s (beside one); session 98: 187 s (beside three) and 145 s (beside the compiler's tests). #61 (pipeline cache) has no number that asks for it.

#97 waits for a project from the owner, from 2026-12-29 (see Blockers).

`python tools/clean.py` (start and end of a sprint) freed 765 GB on `G:` on 2026-12-29: in the worktrees only dependencies are built now, so the first gate in each compiles our crates (328 s in `main`).
Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a worktree (a
cherry-pick with a code map conflict needs `--merged`). Warm: `slot-a`, `slot-b`, `slot-c` (the two `agent-*` ones are removed)
(all their work is on `main` as of session 98, so `--merged` is safe; it goes before the name). Run the gate and `tools/parity.sh` side by side, then compare every view, not the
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

- 2026-12-30 (102): the owner's checks, one after the other, with videos. Passed: the turning bar (#341), the button at the desk (#349), seats (#248), flying (#161), the world's edge (#248), the menu's Locomotion page. Failed and filed: the PS5 pad gives nothing (#195, cause found), #367 to #369 (emotes), #370 and #374 (floor poses), #371 to #373 (camera and looking round). Built: `view --show-keys` (what is pressed and when, in the corner and in the log) and `tools/clean.py --scratch` with the rule for `scratch/` in CLAUDE.md (397 old entries, 721 MB deleted with the owner's yes). Next: the checks from the mirror on, else #366.
- 2026-12-30 (103): the owner's checks went on. Passed: Reset avatar (#319), gestures (#278), Inuinu's and Blackbird's walking (#270), the wings (#107), glass and Cokoro's glow (#110). Filed: #375 (mirror blocky), #376 (menu labels covered), #377 (idle too faint), #378 (Blackbird's feet in the floor when crouching), #379 (outlines don't shrink with the avatar), #380 (no way back to the own size). Built, not gated and not committed: the orbit view's height by dragging with the right button, and its menu moved aside with the arrow keys. Stopped because the owner wanted the PC for a game.
- 2026-12-31 (104): the owner had the session do the desk checks itself, with scripted mouse and keyboard and a recording. Passed: the orbit view's height and the menu moved aside, Cokoro's brightness dial (#110), Ostgaroa's glow (#94, against its gradient texture). Eyes (#178): no result. The owner stopped it as too clumsy and asked for a proper way: #381, for the next sprint. Committed: the orbit view's changes of session 103.
