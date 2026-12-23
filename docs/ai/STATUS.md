# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

First: the findings of the full review of 2026-12-23 (five reviewers, at 1b8a55a), not yet checked by anyone else: `target/scratch/review/`
in the main checkout (`untrusted.md`, `render.md`, `runtime.md`, `anim.md`, `plan.md`; proving tests as `.patch` files beside
them). Check the high ones, file or fix them, write `docs/ai/reviews/2026-12-full-review.md`. `plan.md` also proposes the next ten
issues; it puts what a friend needs to join before new features. After that, as before:

#224 (microphone processing: noise, echo, gain; needs an ADR on libraries and their licences): the last code issue of M1.6, and
people without headphones need it. #227 (one timeout in 24 load runs) waits until it happens again: the load test now prints
the player's connection then. After that M1.7: #203 (reconnect; ADRs 0171 and 0175 settled short stalls), #205 (package loading;
needs `corpus/local`, so not for a sprint worker), #228. As a sprint: #224 with #203 or #241; #239 and #242 are small. #200 needs
the node to know avatar manifests, which comes with #212: not before.

Sprints (ADRs 0160, 0164): build folders are on `G:/civbb-target`, linked as `target`; `tools/slot.sh <name>` prepares a
worktree (a cherry-pick with a code map conflict needs `--merged`). Three are kept with their builds: `slot-a`, `agent-ae9c33efb857f5762`, `agent-aaeebd69debd2ba2e`; reuse them with
`tools/slot.sh --merged <name>`. Build their tests one after another before sending workers (under 100 s each,
`cargo nextest run --workspace --no-run`).

Nothing of voice, visemes, avatar sounds, eyes, the mirror or the VR talk button was ever heard or seen by a person: list below.
The wire changed in place (ADR 0177): build client and node together.

#202's first half is done (its last comment); the rest needs the owner and a friend. Two viewers on one PC: `civbb-node
serve --listen 127.0.0.1:7777 --flight --cert <dir>/node.der`, then `civbb-client view <pkg> --key <key>.pub --world
--connect localhost:7777 --cert <dir>/node.der --cache <dir>/cache` (and `--avatar lean` for the second; `--trackers 10`
gives scripted motion, `--walk R,F,S` walks). After a change to what the node relays, run the load test alone
(`docs/load-test.md`; `--speakers N` adds voice).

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
  Last full run: `corpus/local/unity-ref/scores/s58` (equal to s57 in every state; before #235).
- `X` cycles floor poses (ADR 0119) and the menu has a locomotion page (ADR 0121): tested, never looked at in a window.

## Blockers and needs-user

- **#207**: one to three avatar projects as people really wear them, in `corpus/local/worn/`.
- **By ear and eye** (after `cargo build --release -p civbb-client -p civbb-node`; a real microphone as Windows' default input,
  headphones, Windows' spatial sound off). Node: `target/release/civbb-node serve --listen 127.0.0.1:7777 --flight --cert
  target/node.der`. Two viewers: `target/release/civbb-client view <pkg> --key <key.pub> --world --connect localhost:7777 --cert
  target/node.der --voice push` (T talks).
  - Joining (#218): everyone stands on a ring facing the middle; nobody slides in.
  - Voice (#222, #223): turn while the other talks; walk from 1 m to past 25 m: it fades without a cut. Is 10 m loud enough
    (`Falloff::default()`, `near`)? Switch Windows' default devices while someone talks.
  - Avatar sounds (#226): `target/release/civbb-client view target/scratch/kohzie.civpkg --key corpus/local/unity-ref/key.pub`:
    one sound as it appears, `--copies 4` for several, `--avatar-sounds 0` for none. Loud enough beside a voice?
  - Eyes (#178): `view <a package with eyes> --key <key.pub> --copies 4`: they blink at different times; from within 4 m in
    front of one its eyes follow you.
  - VR talk button (#230): add `--xr`; hold left X: the icon low on the left turns green. `--voice open`: X mutes. Is the icon
    single, sharp and out of the way?
  - Voice page, moving mouths, mark above talkers (#225): six steps in #202's last comment.
  - Whistle (#231): over a line with some loss whistle up and down for 10 s, then talk normally and loudly; also walk into range of
    someone already whistling. No blast, and first words not held back?
  - Mirror (#206): `view target/scratch/kohzie.civpkg --key corpus/local/unity-ref/key.pub --copies 4 --world`: V, then M: your
    avatar with its head, 3 m ahead; walk through it, M again. With `--xr`: menu, Locomotion, Mirror: right depth, single and
    steady? Head there, but still hidden when you look down? Face sharp from 1 to 2 m (else raise `mirror::SCALE`)?
  - Stalled line (#236, #240): while someone talks, switch the Wi-Fi of one side off for 2 to 4 s: heard again at once, no exit.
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

- 2026-12-23 (56): first sprint. #222 voice (ADR 0161), #51 and the export half of #226 (ADR 0162, format v37), #138
  scene memory (ADR 0163) closed; sprint worktrees kept, builds on `G:` (ADR 0164). Filed #228 to #232. Next: #223.
- 2026-12-23 (57): second sprint, eight issues closed: #229, #232, #218 (ADR 0167), #223 (ADR 0165), #178 (ADR 0168), #233
  (ADR 0166), #226 (ADR 0169), #230 (ADR 0170). Filed #233 to #238. Parity
  unchanged, audio callback 0.25 ms of 10 with 12 moving voices. Next: #236.
- 2026-12-23 (58): third sprint, seven issues closed: #93 (ADR 0173), #236 (ADR 0171), #240 (ADR 0175), #225 (ADR 0172), #206 (ADR
  0174), #235 (ADR 0177), #231 (ADR 0176). Filed #239 to #243. Parity unchanged, the mirror costs 0.35 ms of GPU, no
  timeout in 11 load runs with everyone talking (#227). Next: #224.
