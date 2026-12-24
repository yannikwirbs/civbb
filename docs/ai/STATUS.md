# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

The full review of 2026-12-23 is checked and filed: `docs/ai/reviews/2026-12-full-review.md` has the table. All its high findings
about hostile clients and avatars are fixed. The proving tests of the open ones are patches in `scratch/review/`.

**First for the owner: #202**, the first meeting over the internet. `cargo xtask pack` after a push writes the zip, its `README.txt`
is the guide (ADR 0181). Nothing should be built on voice, eyes or the mirror before somebody has heard and seen them.

Code, in this order: #263 (Write Defaults: values are held only while a Write Defaults off motion plays, and motionless states
reset; common toggle set-ups are wrong today, and the recordings are done), #253 (node scale: Megumi's hair is 15 mm off), #251
(MToon 0.x, normal maps without tangents), then #224 (microphone processing; needs an ADR on libraries and their licences), #258
(a test of the assembled client), #203 (reconnect), #250. Parity will move with #263 and #253: look at each difference. For #263
read ADRs 0010, 0065 and 0184 first; its data is in `scratch/write-defaults/` (only on this PC), its rule 6 (across playable
layers) needs a decision. As a sprint: #263 with #251 or #255 and #224; #253 alone, as it touches core, client, render and pipeline, and #254 after it. #205
needs `corpus/local`, #200 needs #212: neither for a sprint worker. #212 is three issues (its last comment).

A question for the owner is open in #97 (see Blockers).

Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a worktree (a
cherry-pick with a code map conflict needs `--merged`). Warm: `slot-a`, `agent-ae9c33efb857f5762`, `agent-aaeebd69debd2ba2e`;
`slot-b` and `slot-c` exist without builds. Run the gate and `tools/parity.sh` side by side, then compare every view, not the
summary only. Scratch files go into `scratch/` of the repo, never under `target/` (each write there asks the owner).

Two viewers on one PC: `civbb-node serve --listen 127.0.0.1:7777 --flight --cert <dir>/node.der`, then `civbb-client view <pkg> --key
<key>.pub --world --connect localhost:7777 --cert <dir>/node.der --cache <dir>/cache` (and `--avatar lean` for the second;
`--trackers 10` gives scripted motion, `--walk R,F,S` walks). After a change to what the node relays, run the load test alone
(`docs/load-test.md`; `--speakers N` adds voice). A change of the wire needs a new `protocol::VERSION`; the gate says so.

No performance work in Phase 1 without a number from the gate scene that asks for it (ADR 0150): 39 real avatars take
0.56 ms of CPU and 0.98 ms of GPU at headset resolution (#209, `view ... --offscreen 4128x2208 --frames N`).

## Now

- M1.1 to M1.3 code done (#195 open in M1.3). M1.4 code done, waiting for the owner. M1.5 done.
- The December review (`docs/ai/reviews/2026-12-review.md`) reordered Phase 1: ADRs 0149 to 0151, issues #201 to #212.
- Direction (ADRs 0152, 0153): creators compile, the hub checks and signs; spikes #213 (UdonSharp) and #214 (Quest) come
  before Phases 2 and 3 are split; in M1.8, #217, #97 and #109 come first. No VRChat SDK on our side, no
  new recordings from it (ADR 0155).
- After any change to materials, dynamics or the renderer: `tools/parity.sh --against <last run> <out dir>` (~1 min with
  a warm texture cache). The ADR 0084 table must not regress; Yumeka's rest worst view is 0.1197, 0.0003 under red.
  Last full run: `corpus/local/unity-ref/scores/s60-252` (917 of 928 views equal to s59-245, the rest within 0.00001).
- `X` cycles floor poses (ADR 0119) and the menu has a locomotion page (ADR 0121): tested, never looked at in a window.

## Blockers and needs-user

- **#202, the first meeting:** `cargo xtask pack`, then HOSTING in the zip's `README.txt` with a friend on another network. Does the
  firewall ask, is the guide enough? Answer `y` to "In the headset?" once, to check the loader with SteamVR.
- **#97, a decision:** it needs a project with the SDK to be developed in, which ADR 0155 rules out on our side. May sessions use a
  project of yours that has it?
- **A copy of `corpus/local`** (Unity references, avatars, the signing key) on another drive: it exists once, and git ignores it.
- **#207**: one to three avatar projects as people really wear them, in `corpus/local/worn/`.
- **By ear and eye** (after `cargo build --release -p civbb-client -p civbb-node`; a real microphone as Windows' default input,
  headphones, Windows' spatial sound off). Node: `target/release/civbb-node serve --listen 127.0.0.1:7777 --flight --cert
  target/node.der`. Two viewers: `target/release/civbb-client view <pkg> --key <key.pub> --world --connect localhost:7777 --cert
  target/node.der --voice push` (T talks).
  - Joining (#218): everyone stands on a ring facing the middle; nobody slides in.
  - Voice (#222, #223): turn while the other talks; walk from 1 m to past 25 m: it fades without a cut. Is 10 m loud enough
    (`Falloff::default()`, `near`)? Switch Windows' default devices while someone talks.
  - Avatar sounds (#226): `target/release/civbb-client view scratch/kohzie.civpkg --key corpus/local/unity-ref/key.pub`:
    one sound as it appears, `--copies 4` for several, `--avatar-sounds 0` for none. Loud enough beside a voice?
  - Eyes (#178): `view <a package with eyes> --key <key.pub> --copies 4`: they blink at different times; from within 4 m in
    front of one its eyes follow you.
  - VR talk button (#230): add `--xr`; hold left X: the icon low on the left turns green. `--voice open`: X mutes. Is the icon
    single, sharp and out of the way?
  - Voice page, moving mouths, mark above talkers (#225): six steps in #202's last comment.
  - Whistle (#231): over a line with some loss whistle up and down for 10 s, then talk normally and loudly; also walk into range of
    someone already whistling. No blast, and first words not held back?
  - Mirror (#206): `view scratch/kohzie.civpkg --key corpus/local/unity-ref/key.pub --copies 4 --world`: V, then M: your
    avatar with its head, 3 m ahead; walk through it, M again. With `--xr`: menu, Locomotion, Mirror: right depth, single and
    steady? Head there, but still hidden when you look down? Face sharp from 1 to 2 m (else raise `mirror::SCALE`)?
  - Stalled line (#236, #240): while someone talks, switch the Wi-Fi of one side off for 2 to 4 s: heard again at once, no exit.
  - Minimise (#247): `civbb-client view --avatar lean --world`, minimise: the CPU load falls to a fraction of a core, and restoring
    shows the picture at once. While connected hold T and minimise: the others stop hearing you, and you don't freeze or
    leave for them. Resize quickly and minimise in the middle of it: the client stays open.
  - World's edge and seats (#248): run off the edge: after 2 s you stand near the middle, and others see you appear there. X, then E
    at the bench: a normal seat. Fly (F), sit down, get up: you stand.
  - In the headset (#247, #248): lying on your back and bending far down before the mirror the avatar doesn't spin; Seated, then My
    height keeps the view; hands close to the face stay visible with a small and a large avatar; with the headset off for a
    minute while someone joins, voices go on.
  - Only with an eye-tracking headset (#235): an avatar without face parameters follows your eyes in the mirror and for others.
- **#174**: headset recheck of #196, #197 and #199 (steps in each issue's last comment); ask when the owner is around.
  Rig: Quest over ALVR into SteamVR, Touch, hand tracking, 120 Hz. #197's guesses to tune: `hands::WRIST_FROM_GRIP` and
  the hand axes. `taro.civpkg` from `corpus/local/unity-glb/Taro.glb` has fingers, `lean` has none. Not checkable on
  this hardware: #168, #172, #175, #177.
- #195 (needs-user once fixed): the owner's only pad is a PS5 DualSense, which gilrs doesn't see.
- #126 (Phase 4, not blocking): register a glTF vendor prefix. #211: the gate before any stranger can join.
- Optional: the power plan parks cores down to 4 % (`CPMINCORES`), so threads on idle cores wake late (ADR 0105).

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-12-23 (58): third sprint, seven issues closed: #93 (ADR 0173), #236 (ADR 0171), #240 (ADR 0175), #225 (ADR 0172), #206 (ADR
  0174), #235 (ADR 0177), #231 (ADR 0176). Filed #239 to #243. Parity unchanged, the mirror costs 0.35 ms of GPU, no
  timeout in 11 load runs with everyone talking (#227). Next: #224.
- 2026-12-24 (59): fourth sprint, eight issues closed: #244 (ADR 0178), #245 (ADR 0179), #246 (ADR 0180), #247, #248 (ADR 0182), #249,
  #257 (ADR 0181), #259. The full review checked and filed (#244 to #261), #262. Parity unchanged. Load test as before (80 players 10.5 MB/s, 0.38 cores; all talking 17.2 MB/s, 1.42 cores, nobody dropped). Next: #202, #252.
- 2026-12-24 (60): #252 closed: negative speeds, cycle offsets, normalised durations, directional trees (ADR 0183) and additive layers
  (ADR 0184) as recorded in Unity, ten golden cases. Two of the review's expected values were wrong: Unity does grow additive
  layers over held slots and plays nothing between opposite directions. Filed #263. Parity unchanged. Next: #263.
