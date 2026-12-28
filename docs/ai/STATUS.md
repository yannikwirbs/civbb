# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

**First: session 99 ended before its three branches were merged.** All are finished and committed; none is on `main`, so no `slot.sh --merged` on them before that. Merge in this order,
then `dotnet test tools/script-compiler/tests` on `main` with both compiler branches in it. Lessons, ADR list lines and issues for them are on `main` already.
1. `sprint/slot-c` (#340, ADR 0301: `OnEnable`, `OnDisable`, `LateUpdate`, `PostLateUpdate`, `DefaultExecutionOrder`). Brief `scratch/340/brief-events.md`. Reviewed: merge. Two checks that no test would miss, for a small follow-up:
   the one at the start of `update` (`src/Start.cs:154`; let `ScriptTests.Play` switch an object off on both `Scene`s between frames) and `LateUpdate` running a pending `Start` first (`Start.cs:173`; a script with both, earlier in the order than the one that switches it on).
2. `sprint/slot-a` (#340, ADR 0302: string functions, `Array.Copy`). Reviewed: merge. Conflicts with slot-c in STATE.md's "Supported" line (keep both) and in the code map.
3. `sprint/slot-b` (#346, the last part: scripts over the network). Brief `scratch/346/brief-final.md`. **Reviewed, not to be merged yet**: two defects leave clients apart for good, and two are small; all with their fixes in
   `scratch/346/review.md` and #346's last comment. One worker in that worktree with both files, then a review of the fixes. After the merge close #346; the load test, alone, is still to be run. What it leaves: #357, #358.

**Then #349 part b (holding), ADR 0303**: `scratch/349/brief-hold-host.md` is the host's and the compiler's half; the client's half (hands, `Frame::moved` and `held`) needs a brief after #346 is on `main`, the exporter (`ScriptScene.cs`, `Kinds` and `Properties`) a
few lines. Small ones: #353, #356, #359. This is the first sprint by ADR 0304: planners read, the coordinator opens no code. Compare `python tools/context_use.py <transcript>` with session 99 (36 k tokens at the start, 254 k when it ended).

The full review of 2026-12-23 is checked and filed: `docs/ai/reviews/2026-12-full-review.md` has the table. All its high findings
about hostile clients and avatars are fixed. The proving tests of the open ones are patches in `scratch/review/`.

**For the owner: #202**, the first meeting over the internet, now with the toy box: people make, take, hand over and wear things (#298, #299), and some of them change what one sees or lay an image over it (#300), and hands grab hair, tails and skirts (#261).
`cargo xtask pack` after a push writes the zip, its `README.txt` is the guide (ADR 0181). Wire 10 and format 41 are new: everybody needs the
same new zip, and packages built before have to be built again. Nothing else should be built on voice, eyes or the mirror before somebody has heard and seen them.

**#194 is built** (ADR 0277): the image `ghcr.io/yannikwirbs/civbb-node:wire-10`, compose file, Pelican egg, `docs/host-a-server.md`. GitHub runs and joins it on every push that
touches the node. Open until the owner has it running from the egg and a friend joins. A new `protocol::VERSION` needs the new tag in egg and compose file (a test says so).

**#109** (pose states), for a session of its own, not for workers: rendering each state from rest comes first (its last comment); Yumeka is red from
`VelocityX=1` on because the states stack. #110 is closed (ADR 0274: glass writes depth).
**Next #346, its last part**: the scripts over the network. The node keeps and passes on the table (ADR 0298, `node/src/world.rs`), the client's network side brings and sends it (`client/src/net/shared.rs`, tested by two clients on a real node in
`client/tests/shared.rs`), and scripts know the players (ADR 0299, `client/src/scripts/players.rs`). Missing is only what connects the script thread with `Network::shared`: `scratch/346/brief-scripts.md` is ready for one worker (name the worktree in the prompt), with its corrections at the end.
Nothing sends `World` yet, so players see no change. After it: the load test, alone, and try it with two viewers and the test world.
#340's small things: delayed events (ADR 0300), `string.Equals`, Base64 and `GetComponent(typeof(T))` are built, #350 (casts between engine types) is closed. What the projects lack: `sh tools/script-lacks.sh VRCBilliards 60`, 5 s; billiards' rest is in #340's last comment.
**#351 part 2 is built** (ADR 0296): the client shows and plays what scripts change; the Unity test scene ran in it for 300 frames. Left: part 3, material values by Unity's property names, which needs a decision first; and three limits in the ADR (a trigger with an
`Interact` can't be pressed, a mesh wanted by two objects shows once, meshes without a collider block), which wait for a real world that compiles.
#349 part b (holding) needs its design first; `VRC_Pickup` waits for it. #353 (casts of arrays) is small.
3d ports `scratch/213/play/Game.cs` and `world/scene/Scene.cs`. Read ADRs 0276, 0278 to 0300 as needed. #343 is closed: Unity's *Export world* takes UdonSharp scripts along
(ADR 0292; never tried on a real UdonSharp project). An earlier comment of #340 names three silent
differences around `object`. The gate doesn't test the compiler: `dotnet test tools/script-compiler/tests` (15 s). #127 (events) needs the
script host first, #228 (VRAM budget) needs a number that asks for it. #242 waits for an avatar that needs it. #270, #260 and #238
are closed (ADRs 0261 to 0263): FX has VRChat's default mask, Unity has a menu entry that exports and compiles, and curves drive audio sources. A project without the SDK, with
all packages imported, is `scratch/217/nosdk` in the worktree `slot-b`; `scratch/217/export.sh` and `diff.py` export and compare (absolute paths).
`pipeline/tests/unity_dialect.rs` is at 954 of 1,000 lines: split it before the next test.
#300 is closed with all three parts (ADRs 0253, 0255, 0257). The effects' pass is still to be measured at headset resolution (no flag of the viewer switches it on).
#205 (loading) is closed: 13 avatars show in 0.7 s from a warm cache (ADR 0252).
#204 (safety) is closed with all its parts. `client/src/view.rs` is at 940 of 1,000 lines, `node/src/things.rs`
at 974, `client/src/island.rs` at 944: split them before adding there. Two tests fail now and then beside builds: #354 (a real race in the hub, small) and #355. #276 waits for somebody new to get from a link to a friend without a command line; uploading has its page now (#338, ADR 0273). Avatar fidelity: #270 (check first what runs without the SDK). #280 stays open for its median: gates on main with ADR 0238 so far 157, 69, 115,
98, 87, 126 (beside a parity run), 91, 95, 99, 59, 101, 148 (beside parity and two workers), 104, 130 and 96 s (these partly beside workers' builds) (before: 150 s); session 78: 67, 74 and 178 s (beside release builds); session 79: 158 s (beside a worker) and 176 s (beside parity); session 80: 200 s (beside a worker) and 58 s; session 81: 92 and 141 s (beside a worker, after a format change); session 84: 177, 222 and 159 s (beside workers, parity or release builds); session 90: 53 s (beside a worker); session 91: 119 and 207 s (beside three workers), 57 s (beside one); session 96: 148 and 219 s (beside two or three workers), 77 s; session 97: 184 s (beside two workers) and 147 s (beside one); session 98: 187 s (beside three) and 145 s (beside the compiler's tests). #61 (pipeline cache) has no number that asks for it.

#97 waits for a project from the owner, from 2026-12-29 (see Blockers).

Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a worktree (a
cherry-pick with a code map conflict needs `--merged`). Warm: `slot-a`, `slot-b`, `slot-c`, `agent-ae9c33efb857f5762`, `agent-aaeebd69debd2ba2e`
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
- `X` cycles floor poses (ADR 0119) and the menu has a locomotion page (ADR 0121): tested, never looked at in a window.

## Blockers and needs-user

**What the owner checks by hand is in `docs/owner-checks.md`,** with commands and a box each. New checks go there, not here; what is ticked goes out, and
notes under a box become issues. The owner wants to do them in one go on 2026-12-29: ask for the notes.

- #202 (first meeting), #174 with #196, #197, #199 (headset) and #195 (PS5 pad) wait for those checks.
- #97 is blocked until the owner has a project with Modular Avatar or VRCFury (ask from 2026-12-29); ADR 0155 rules out our own SDK project. #207 waits for worn avatars.

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-12-28 (97): thirty-eighth sprint, two workers at once: #340 part 3c2 in two halves (synced fields as bytes, network events, new owners, ADR 0297), and one compiled script run on two real hosts. ADR 0298 decided for #346 (the node keeps owners and states as a table it doesn't read) and its wire built, protocol 10; briefs for the node and for the client's players written, the third drafted. The billiards world lacks 20 things instead of 25. #352 not reproduced in 400 runs; its test now says more. No handoff, no failed try, no parity run: nothing that is drawn changed. Next: #346; #202 and #194 by the owner, who needs the new image tag `wire-10`.
- 2026-12-28 (98): thirty-ninth sprint, four workers (three at once): #346 but for its last part (the node's table of owners and states; the client's network side, by the coordinator, and two clients that share through a real node; scripts know who is there, where and by which name, and the speeds they set count, ADR 0299), #350 closed (casts, `as` and `is` between engine types), #340's delayed events (ADR 0300), `string.Equals`, Base64, `GetComponent(typeof(T))`. Filed: #353, #354, #355. No handoff, no failed try, no parity run: nothing that is drawn changed. Next: #346's last part, brief ready; #202 and #194 by the owner.
- 2026-12-28 (99): fortieth sprint, three workers at once: #354 (a token is given only after the node has carried out the removals before it) and #355 on `main`; #346's last part and two parts of #340 finished on their branches, not merged (see Next). ADR 0303 (holding) and its first brief. The coordinator's window was full before the first report, mostly with code read for briefs: ADR 0304 gives the reading and the reviews to planners. Filed: #356 to #359. No handoff, no failed try, no parity run. Next: the merges, then #349.
