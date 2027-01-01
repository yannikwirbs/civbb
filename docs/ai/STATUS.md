# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

**#390 is built** (ADR 0322): `view --record <dir>` records a desk session, a scenario's `desk = "<file>"` plays it again. It stays open for the owner's real session (Blockers). When there is one in `scratch/desk/`:
write a scenario with `desk`, play it, `play query <run folder> mark` gives the times, then `pictures` around them and one contact sheet, no video; close #390 with what that showed, and look again
at whether a local vision model is worth trying (ADR 0321).

**First: the owner goes into the headset again (#174), everything for it is on `main`:** #402 (a hand's ray means what it passes closely, ADR 0331), #403 (the thumb glides, ADR 0332), #399. Build the release client,
then `scratch/174/quests.cmd`. Everybody needs a new zip: **wire 11** (#371), nodes the image `wire-11`.
**For a session meanwhile:** #372 (orbit view loses the avatar: builds on `Player::heading()` of ADR 0333; `orbit.toml` turns red when it is fixed), #413 (a triangle without area makes a body hang in the air; small, before real worlds),
#414 (slow walking on HAOLAN and Inuinu), #406 (Blackbird lies on its tail), #411 (new toys appear in front of the knees), #378 (needs its own planner and a comparison with Unity).

**Session 112's sprint** closed the poses (#370, #374, #387, #369, #377, #388, #405; ADRs 0329, 0334), the view at the desk (#371, #373; ADR 0333) and the rays into large worlds (#407, ADR 0335; left: #408 moving meshes,
#415 build the tree on the loading thread once instances load real worlds). Avatar packages in today's format: `.claude/worktrees/slot-a/scratch/379/pkg` (keep).

**#174: second session looked at** (`scratch/174/recordings/1798761833.jsonl`). The owner: a lot seems fine, the mirror is crisp. Fixed: the red button never worked in the headset (no ray in the viewer, only in
tests); the avatar sits on a bench though the player stands in the room (#399, ADR 0330). The remote did work, but the bar it stops is high above and behind the button; the quests say so now.
Left: the headset's own view in a replay (a camera at the recorded head pose that also draws menu, ray,
dot and board), #391 (arm lengths), #392 (open the menu with bare hands), #394 (an absurd viewpoint), #404 (floor poses).

**#381 goes on** (scripted runs of the client, the owner's wish). Built: `civbb-client play <scenario>` with fixed clock, steps, pictures and state log (ADR 0312), expectations and `cargo xtask play` (ADR 0316),
shots of the same moment from several cameras with an object mask (ADR 0314), named cameras, differences of two moments, contact sheets, curves and videos (ADR 0317). Scenarios so far: `eyes`, `crouch`. Next:
- Part 4 is half built (`first_person`, `orbit`, `mirror`, `fade`, steps `menu`, `dial`, `resize`); what is left is listed at the end of `scratch/381/brief-part4.md`: the other scenarios of the issue, the known bugs with `known = <issue>`, and what they cover leaves `docs/owner-checks.md`. Scenarios run without a node; network and voice are on the wall clock.

**GitHub CI:** was red on `f3882fc7` (an import that only Windows used; fixed). On `38fc76ae` `scripts::a_held_key_moves_a_node` passed and its process then died with SIGABRT, on Linux only, seen once (#334 has other
crashes on lavapipe).

ADR 0321's effect in the sprint of session 110: $38 for 7 closed issues and three parts of others ($54 for 8 the sprint before); planners peaked at 119 to 163 k tokens, one over the
150 k wanted; reviewers at 37 to 101 k.

**The owner's checks at the desk** (`docs/owner-checks.md`, part 1) wait for #381; don't ask the owner to go on with them by hand. The bugs they found, still open: #195 (read the pad's HID reports directly; its comment has the
measurements), #372, #378. If a check by hand is needed all the same: `view --show-keys`, with
`--data scratch/checks/data`. What scenarios can do of part 1 was done in session 106.

**Small, beside #381:** #385 (0xc0000005 in tests that make Vulkan devices, five so far; since ADR 0336 at most 4 run at once: if a gate shows it again, that didn't help), #410 (a hub test that hung once; it names its
slow case now). Gates beside three builds and the owner's game went red four times in session 112 on tests that pass alone: with a game running, two builders at most. #397 (`view --offscreen` hides load errors), #398 (time the full-size mirror when one looks away and back, before #206), #400 (decoded textures outside the budget of #395).
#395 is closed (ADR 0328): packing Taro peaks at 6.2 GiB instead of 17.2 GB, in half the time, same bytes. The next parity run takes about 15 minutes longer, once.
Then #337 part 2 (`scratch/337/outline.md`; part 1 is built, ADR 0307), #362
(`VRCObjectSync`: without it others see a held thing move only if a script syncs it; needs its design), #382 and #383 (what #351 and #349 left). #349, #351, #363 and #366 are closed.
Everything of session 112 is on `main`, so `slot.sh --merged` is safe for all worktrees (`slot-a` to `slot-e`).

The full review of 2026-12-23 is checked and filed: `docs/ai/reviews/2026-12-full-review.md` has the table. All its high findings
about hostile clients and avatars are fixed. The proving tests of the open ones are patches in `scratch/review/`.

**For the owner: #202**, the first meeting over the internet, now with the toy box: people make, take, hand over and wear things (#298, #299), and some of them change what one sees or lay an image over it (#300), and hands grab hair, tails and skirts (#261).
`cargo xtask pack` after a push writes the zip, its `README.txt` is the guide (ADR 0181). Wire 11 and format 41 are new: everybody needs the
same new zip, and packages built before have to be built again. Nothing else should be built on voice, eyes or the mirror before somebody has heard and seen them.

**#194 is built** (ADR 0277): the image `ghcr.io/yannikwirbs/civbb-node:wire-11`, compose file, Pelican egg, `docs/host-a-server.md`. GitHub runs and joins it on every push that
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

- **#174, the headset again** (build the release client first), `scratch/174/quests.cmd`: sit down on the bench with B, standing in the room; point at the red button until a ring shows, pinch, and look up at the yellow
  bar. Body trackers: calibrate once again first (#197).
- **#416:** may a session run the check of `unthrottle.py` (it starts the keep-awake holder on a temporary folder and reads its children's priority)? Auto mode denied it.
- **#390:** one real desk session of a few minutes with F9 at something wrong; the command is at the top of part 1 of `docs/owner-checks.md`.
- #202 (first meeting), #174 with #196, #197, #199 (headset) and #195 (PS5 pad) wait for those checks.
- #97 is blocked until the owner has a project with Modular Avatar or VRCFury (ask from 2026-12-29); ADR 0155 rules out our own SDK project. #207 waits for worn avatars.

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-12-31 (110): sprint. Closed: #375, #376, #379, #386, #389, #393, #395. #174's body, elbows and bare hands fixed on the owner's recording (ADR 0323); #381 parts 2b, 3b2 and 3c; Windows had kept background builds on the four efficiency cores, the gate went from 28 minutes to 3 (ADR 0326); packing an avatar took 17 GB, which the owner noticed (ADR 0328); a late script is no longer stopped for good (ADR 0327). Reviews by fresh agents found a real defect in five of eight branches, two of them serious (hands that close by themselves, `play` deleting a user's file). Planned: #370. Filed: #391 to #401.
- 2027-01-01 (111): the owner's second headset recording. Replays of it are exact now (own frames, the window's menu; ADR 0330), which showed: no hand ever had a ray for buttons in the viewer, nothing lowered the play space on a bench (#399 closed), the thumb's jump is in Quest's tracking (#403), pinches miss the button by 3 to 20 degrees (#402). CI on Linux fixed. Filed: #402 to #404.
- 2027-01-01 (112): sprint. Closed: #369, #370, #371, #373, #374, #377, #387, #388, #396, #401, #402, #403, #405, #407, #409, #412. Poses rest on the skin and every avatar sits, claps and breathes (ADRs 0329, 0334); at the desk the view turns apart from the body and the eye goes where the posture has the head (ADR 0333, wire 11); hands mean what they pass closely (ADR 0331), the thumb glides (ADR 0332); rays and walking in a world of 250,000 triangles from 100 ms to under 0.2 (ADR 0335); #381 part 4's first half. Reviews found a defect in every branch but two before it was merged. Filed: #406, #408, #410, #411, #413 to #416.
