# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

The full review of 2026-12-23 is checked and filed: `docs/ai/reviews/2026-12-full-review.md` has the table. All its high findings
about hostile clients and avatars are fixed. The proving tests of the open ones are patches in `scratch/review/`.

**For the owner: #202**, the first meeting over the internet, now with the toy box: people make, take, hand over and wear things (#298, #299), and some of them change what one sees or lay an image over it (#300), and hands grab hair, tails and skirts (#261).
`cargo xtask pack` after a push writes the zip, its `README.txt` is the guide (ADR 0181). Wire 9 and format 41 are new: everybody needs the
same new zip, and packages built before have to be built again. Nothing else should be built on voice, eyes or the mirror before somebody has heard and seen them.

**#194 is built** (ADR 0277): the image `ghcr.io/yannikwirbs/civbb-node:wire-9`, compose file, Pelican egg, `docs/host-a-server.md`. GitHub runs and joins it on every push that
touches the node. Open until the owner has it running from the egg and a friend joins. A new `protocol::VERSION` needs the new tag in egg and compose file (a test says so).

**#109** (pose states), for a session of its own, not for workers: rendering each state from rest comes first (its last comment); Yumeka is red from
`VelocityX=1` on because the states stack. #110 is closed (ADR 0274: glass writes depth).
**Next #340 part 3c1**, players and owners in world scripts: the brief for a worker is written (`scratch/340/brief-players.md`; fill in the worktree) and ADR 0295 has the whole interface.
After it 3c2 (synced fields and network events between module and host, the same ADR), then #346 (over the network); the rest of what billiards lacks is small: `Convert.To/FromBase64String`,
`string.Equals`, `VRC_Pickup` with `Drop` and `typeof`, `List<T>` (`sh tools/script-lacks.sh VRCBilliards 60`, 5 s). **#351 part 2**, the client, can run beside it: `client/src/scripts.rs` fills
`Scene::with_components` from `Scripts::assets` and `objects` (ADR 0294) before `start`, then shows `take_changes` and `take_deeds` each frame; no brief yet; blend shapes' start weights come from the mesh;
check whether a mesh has tangents when a script gives it a normal-mapped material. Until then a script that uses a component from the inspector stops the world's scripts in the client.
#349 part b (holding) needs its design first. #350 (casts between engine types) is designed in its comment; it changes the same files as 3c: before or after, not beside.
3d ports `scratch/213/play/Game.cs` and `world/scene/Scene.cs`. Read ADRs 0276, 0278 to 0295 as needed. #343 is closed: Unity's *Export world* takes UdonSharp scripts along
(ADR 0292; never tried on a real UdonSharp project). An earlier comment of #340 names three silent
differences around `object`. The gate doesn't test the compiler: `dotnet test tools/script-compiler/tests` (15 s). #127 (events) needs the
script host first, #228 (VRAM budget) needs a number that asks for it. #242 waits for an avatar that needs it. #270, #260 and #238
are closed (ADRs 0261 to 0263): FX has VRChat's default mask, Unity has a menu entry that exports and compiles, and curves drive audio sources. A project without the SDK, with
all packages imported, is `scratch/217/nosdk` in the worktree `slot-b`; `scratch/217/export.sh` and `diff.py` export and compare (absolute paths).
`pipeline/tests/unity_dialect.rs` is at 954 of 1,000 lines: split it before the next test.
#300 is closed with all three parts (ADRs 0253, 0255, 0257). The effects' pass is still to be measured at headset resolution (no flag of the viewer switches it on).
#205 (loading) is closed: 13 avatars show in 0.7 s from a warm cache (ADR 0252).
#204 (safety) is closed with all its parts. `client/src/view.rs` is at 940 of 1,000 lines, `node/src/things.rs`
at 974, `node/src/instance.rs` at 946: split them before adding there. #276 waits for somebody new to get from a link to a friend without a command line; uploading has its page now (#338, ADR 0273). Avatar fidelity: #270 (check first what runs without the SDK). #280 stays open for its median: gates on main with ADR 0238 so far 157, 69, 115,
98, 87, 126 (beside a parity run), 91, 95, 99, 59, 101, 148 (beside parity and two workers), 104, 130 and 96 s (these partly beside workers' builds) (before: 150 s); session 78: 67, 74 and 178 s (beside release builds); session 79: 158 s (beside a worker) and 176 s (beside parity); session 80: 200 s (beside a worker) and 58 s; session 81: 92 and 141 s (beside a worker, after a format change); session 84: 177, 222 and 159 s (beside workers, parity or release builds); session 90: 53 s (beside a worker); session 91: 119 and 207 s (beside three workers), 57 s (beside one). #61 (pipeline cache) has no number that asks for it.

#97 waits for a project from the owner, from 2026-12-29 (see Blockers).

Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a worktree (a
cherry-pick with a code map conflict needs `--merged`). Warm: `slot-a`, `slot-b`, `slot-c`, `agent-ae9c33efb857f5762`, `agent-aaeebd69debd2ba2e`
(all their work is on `main` as of session 95, so `--merged` is safe; it goes before the name). Run the gate and `tools/parity.sh` side by side, then compare every view, not the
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

- 2026-12-28 (93): one issue by one session: #340 part 3 split in four and 3a built: scripts get `Interact` and the pickup events through a new export, `SendCustomEvent` works, the attributes only the editor reads bind (ADR 0290); `tools/script-lacks.sh` lists what the compiler lacks for each of the ten projects (none compiles yet). #349 filed: nothing in the client raises these events. No handoff, no failed try, no parity run: avatars take the same path as before. Next: #340 part 3b; #202 and #194 by the owner.
- 2026-12-28 (94): thirty-fifth sprint, three workers: #340 part 3b (scripts use engine components, assets, material values, `Text`, sounds; the host keeps the values and tells what changed; `wants` says what can be pressed, ADR 0291), #343 closed (part 3: the Unity exporter writes `world.json` and compiles the scene's UdonSharp scripts with Unity's own .NET, ADR 0292). The billiards world lacks 144 things instead of 283, nearly all of them players and `Networking`. Filed: #350, #351; #349 split, its first half briefed. No handoff, no failed try, no parity run: avatars take the same path as before. Next: #349 part a; #202 and #194 by the owner.
- 2026-12-28 (95): thirty-sixth sprint, three workers: #349 part a (what a script has an `Interact` for is ringed and pressed with E or a trigger, ADR 0293; a button in the test world), #351 split in three and part 1 built in two halves at once (a world's document says which components its objects have and which assets its scripts may name, ADR 0294; the Unity exporter writes them, the compiler of packages keeps them). ADR 0295 (players, owners, synced fields) decided and its first brief written; #350 designed. No handoff, no failed try, no parity run: avatars take the same path as before. Next: #340 part 3c1 and #351 part 2; #202 and #194 by the owner.
