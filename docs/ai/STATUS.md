# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

The full review of 2026-12-23 is checked and filed: `docs/ai/reviews/2026-12-full-review.md` has the table. All its high findings
about hostile clients and avatars are fixed. The proving tests of the open ones are patches in `scratch/review/`.

**File this issue first** (a cloud session had no right to; `/continue` or `/sprint`, before other work). It is a long-term goal: don't start on it.
`tail -n +3 docs/ai/pending-issues/large-events.md | tools/issue.sh new "Phase 3 Quest and pipeline at scale" area:client,area:render,area:pipeline,area:node
"Large events: hundreds of different avatars in one instance"` (one line). Then comment on #275 that its download should not rule out fetching
a cheap version of an avatar later, and delete the file and this paragraph.

**First for the owner: #202**, the first meeting over the internet. `cargo xtask pack` after a push writes the zip, its `README.txt`
is the guide (ADR 0181). Nothing should be built on voice, eyes or the mirror before somebody has heard and seen them.

Code, in this order, the hub: #275 (packages), #276 (the client's front end; split it first), #279, #277; #267 and #200 are possible now that the node knows accounts.
Avatar fidelity beside it: #270 (VRChat's default FX mask: check first what runs without the SDK), #281, #278, #283.
As a sprint: #275 with #278 or #281. #205 needs `corpus/local`: not for a sprint worker. The next sprint is the first with `sprint-worker`,
`tools/merge.sh` and refill before merge (ADR 0206): compare it with the baseline in `scratch/loop-todo.md` and tick what holds. #280 stays
open for its gate median (60 s or less); alone on the PC a gate takes 53 s after a `client` edit, 74 s after a `format` edit (ADR 0208). A
branch from before 2026-12-25 that adds a test file needs its `mod` line in the crate's `tests/all.rs`; the gate says so.

#97 waits for a project from the owner, from 2026-12-29 (see Blockers).

Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a worktree (a
cherry-pick with a code map conflict needs `--merged`). Warm: `slot-a`, `slot-b`, `slot-c`, `agent-ae9c33efb857f5762`, `agent-aaeebd69debd2ba2e`
(all need `--merged`). Run the gate and `tools/parity.sh` side by side, then compare every view, not the
summary only (`python scratch/cmp_parity.py <old run> <new run>`). Scratch files go into `scratch/` of the repo, never under `target/` (each write there asks the owner).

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
  Last full run: `corpus/local/unity-ref/scores/s64-272` (equal to s63-265 in all 928 views).
- `X` cycles floor poses (ADR 0119) and the menu has a locomotion page (ADR 0121): tested, never looked at in a window.

## Blockers and needs-user

- **#202, the first meeting:** `cargo xtask pack`, then HOSTING in the zip's `README.txt` with a friend on another network. Does the
  firewall ask, is the guide enough? Answer `y` to "In the headset?" once, to check the loader with SteamVR.
- **#97, from 2026-12-29 (ask then, not before):** there is no project with Modular Avatar or VRCFury to develop it in. The owner looks at making
  one: a new avatar project in the Creator Companion with both tools and an avatar wearing an outfit that uses them. It would serve
  #207 too. Blocked until its path is known; ADR 0155 rules out our own SDK project.
- **A copy of `corpus/local`** (Unity references, avatars, the signing key) on another drive: it exists once, and git ignores it.
- **#207**: one to three avatar projects as people really wear them, in `corpus/local/worn/`.
- **By ear and eye** (after `cargo build --release -p civbb-client -p civbb-node`; a real microphone as Windows' default input,
  headphones, Windows' spatial sound off). Node: `target/release/civbb-node serve --listen 127.0.0.1:7777 --flight --cert
  target/node.der`. Two viewers: `target/release/civbb-client view <pkg> --key <key.pub> --world --connect localhost:7777 --cert
  target/node.der --voice push` (T talks).
  - Joining (#218): everyone stands on a ring facing the middle; nobody slides in.
  - Voice (#222, #223): turn while the other talks; walk from 1 m to past 25 m: it fades without a cut. Is 10 m loud enough
    (`Falloff::default()`, `near`)? Switch Windows' default devices while someone talks.
  - Microphone processing (#224), alone, on speakers: `cargo test --release -p civbb-audio --test all by_hand -- --ignored
    --nocapture` records 25 s: speak and type, be quiet from 10 to 18 s while a voice plays, speak again. Compare
    `scratch/microphone-before.wav` and `-after.wav`. With a second person and `--voice open`, one on speakers: does the other
    hear themselves, are words swallowed when both talk? On headphones: is the start of a sentence cut? Toggles: Voice, Microphone.
  - Reconnecting (#203): pull one side's Wi-Fi for a minute: after about 10 s the title says "reconnecting", 5 s later the others
    vanish; back on, within 15 s you are in the same spot, seen and heard. Stop the node for half a minute and start it again:
    everyone returns by themselves. Let a PC or headset sleep while in an instance. Is the menu's "Voice (reconnecting)" enough in VR?
  - Materials and mirrored parts (#251, #253): AliciaSolid's face is lit, Seed-san's clothes show folds, VRM_COKORO's yellow glows
    less. An accessory mirrored by scale X = -1 with a single-sided material looks as in Unity, and its PhysBones hang and swing like
    its twin's (#254). A PhysBone part hidden by scale 0 comes back in its rest shape.
  - Avatar sounds (#226): `target/release/civbb-client view scratch/kohzie.civpkg --key corpus/local/unity-ref/key.pub`:
    one sound as it appears, `--copies 4` for several, `--avatar-sounds 0` for none. Loud enough beside a voice?
  - Doppler (#237), with an avatar that has looping music at Doppler Level 1 or more: another player runs or flies closely past: the pitch
    glides down without steps. Your own music stays steady while you walk, run and teleport; no chirp from swinging the camera.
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
  - Hub (#274): two accounts meet by an invite link; the steps are in `crates/hub/README.md` and `examples/visit.rs`.
  - An avatar resized by its root, and one with an outfit switched by the Mesh Renderer's checkbox (#256): export both again; size, eye
    height and hands are right, the outfit starts hidden and toggles. An animated Poiyomi or lilToon emission is as bright as in Unity (#239).
    Toggles that fade show both parts during the fade (#272).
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

- 2026-12-24 (63): sixth sprint, seven issues closed: #241, #254 (ADR 0192), #255 (ADR 0193), #264 (ADR 0194), #237 (ADR 0195), #266
  (ADR 0196), #265 (ADR 0197); and a closing node no longer announces leaves (#203). Parity unchanged. Filed #268 to #272. Next: #202, #256.
- 2026-12-25 (64): seventh sprint, eight issues closed: #256 (ADR 0198), #269 (ADR 0199), #268 (ADR 0200), #273 (ADR 0201), #271 (ADR 0202),
  #239 (ADR 0203), #274 (ADR 0204), #272 (ADR 0205); #212 split into #273 to #276. The loop audit's changes (ADRs 0206, 0207). Filed #273 to
  #283. Next: #202, #280.
- 2026-12-25 (65): #280, the gate: one integration test program per crate and no empty doctest run (ADR 0208), build work after an edit
  500 s to 80 s; open until the next sprint's median. #284 fixed: the PC slept despite ADR 0207, a process holds it awake now (ADR 0209).
  Next: #202, #275.
