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
**Next #340 part 2b** (text), then **2c** (`foreach`, `switch`, `?.`, statics, `object`): one worker each, one after the other, they change the same files. Both briefs are written:
`scratch/340/brief-b.md` and `brief-c.md` in the main checkout (fill in the worktree), the tables of Unity's float text lie beside them. Part 2a is on `main` (ADR 0280). Then #340 part 3: the ten
real projects. Beside it, in the client: #342 (keys and buttons for scripts), #345 (collision that follows them), #344 (a note in the headset); #346 (scripts in step between players) and #343 (an
exporter for worlds) need a design and a split first. #341 is closed: a world's package names its module, the client runs it on a thread of its own (ADR 0281), the test world has a turntable.
Read ADRs 0276 and 0278 to 0281 first. The gate doesn't test the compiler: `dotnet test tools/script-compiler/tests` (10 s). The spike's code is in `scratch/213/` of the main checkout, the sources in
`corpus/local/udonsharp/`. Nothing else is prepared; #127 (events) needs the script host first, #228 (VRAM budget) needs a number that asks for it. #242 waits for an avatar that needs it. #270, #260 and #238
are closed (ADRs 0261 to 0263): FX has VRChat's default mask, Unity has a menu entry that exports and compiles, and curves drive audio sources. A project without the SDK, with
all packages imported, is `scratch/217/nosdk` in the worktree `slot-b`; `scratch/217/export.sh` and `diff.py` export and compare (absolute paths).
`pipeline/tests/unity_dialect.rs` is at 954 of 1,000 lines: split it before the next test.
#300 is closed with all three parts (ADRs 0253, 0255, 0257). The effects' pass is still to be measured at headset resolution (no flag of the viewer switches it on).
#205 (loading) is closed: 13 avatars show in 0.7 s from a warm cache (ADR 0252).
#204 (safety) is closed with all its parts. `client/src/view.rs` is at 930 of 1,000 lines, `node/src/things.rs`
at 974, `node/src/instance.rs` at 946: split them before adding there. #276 waits for somebody new to get from a link to a friend without a command line; uploading has its page now (#338, ADR 0273). Avatar fidelity: #270 (check first what runs without the SDK). #280 stays open for its median: gates on main with ADR 0238 so far 157, 69, 115,
98, 87, 126 (beside a parity run), 91, 95, 99, 59, 101, 148 (beside parity and two workers), 104, 130 and 96 s (these partly beside workers' builds) (before: 150 s); session 78: 67, 74 and 178 s (beside release builds); session 79: 158 s (beside a worker) and 176 s (beside parity); session 80: 200 s (beside a worker) and 58 s; session 81: 92 and 141 s (beside a worker, after a format change); session 84: 177, 222 and 159 s (beside workers, parity or release builds); session 90: 53 s (beside a worker). #61 (pipeline cache) has no number that asks for it.

#97 waits for a project from the owner, from 2026-12-29 (see Blockers).

Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a worktree (a
cherry-pick with a code map conflict needs `--merged`). Warm: `slot-a`, `slot-b`, `slot-c`, `agent-ae9c33efb857f5762`, `agent-aaeebd69debd2ba2e`
(all their work is on `main` as of session 90, so `--merged` is safe; it goes before the name). Run the gate and `tools/parity.sh` side by side, then compare every view, not the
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

- 2026-12-28 (88): thirtieth sprint, three issues closed: #213 (UdonSharp spike: a billiards world's scripts run as Wasm, bit-equal to .NET, from an emitter of our own, ADR 0276) by three workers, #290 (on Linux the hub's upload checker keeps only the system calls it needs, tried in WSL; systemd unit, ADR 0275) and #234 (the first page names the licences' folder) by the coordinator. #195: the client says which gamepads it sees, the owner's pad has to be tried. #339 and #340 filed, the start of Phase 2. One handoff for context, no failed try there. No parity run: nothing drawn changed. Next: #202 by the owner, #109, #339.
- 2026-12-28 (89): thirty-first sprint: #339 closed (scripts run in wasmtime within limits, host calls 2 to 41 ns, fuzzed, ADR 0278) by a worker, #340 part 1 (the compiler as a tool in the repository, strings and arrays freed by a copying collector, 41 tests against .NET, ADR 0279) by two workers, one handoff for context; #194 built (Docker image, Pelican egg, clean stop, ADR 0277), open for the owner. The coordinator joined host and compiler in a test. #341 filed. No failed try, no parity run: nothing drawn changed. Next: #340 part 2, #341; #202 and #194 by the owner.
- 2026-12-28 (90): thirty-second sprint, two workers: #340 part 2a (properties, inheritance with virtual calls, casts, FieldChangeCallback, `Start` and `Update` only on active objects, ADR 0280), #341 closed (a world's scripts run in the client on a thread of their own, one frame behind; the test world has a turntable, ADR 0281). The coordinator split part 2 in three and measured how Unity's Mono prints floats (7 digits, halves away from zero: 600,032 floats without a difference). #342 to #346 filed. No failed try, no parity run: no avatar is drawn otherwise. Next: #340 part 2b and 2c from the written briefs; #202 and #194 by the owner.
