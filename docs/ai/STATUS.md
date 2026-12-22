# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.5 Protocol, instance server and nodes (https://github.com/yannikwirbs/civbb/milestones); M1.4 is
open for the owner's headset recheck (#174) only.

## Next

#190's load generator first, then #188, then #189 (ADR 0150). Read #188's last comment: the relay moves from "each
pose to everyone at once" to a tick per instance (`crates/node/src/instance.rs`, `Event::Pose` arm); the generator
gives the before and after. Deltas need no change when a receiver skips states: bases are per receiver. The jitter
buffer follows lower rates on its own (5 Hz: about 200 ms + transit); keep relaying each pose's `time` unchanged. Pose
datagrams are 153 B full 10-point, 46 desktop, plus 55 to 60 B of packet around each.

Then, before M1.6: the first half of #202 (two viewer windows on this PC, looked at; nobody has yet). Two viewers on one PC: `civbb-node serve --listen 127.0.0.1:7777 --flight --cert
<dir>/node.der`, then `civbb-client view <pkg> --key <key>.pub --world --connect localhost:7777 --cert <dir>/node.der
--cache <dir>/cache` (and `--avatar lean` with the same `--key <key>.pub` and `--cache` for the second; `--trackers 10` gives
scripted motion).

No performance work in Phase 1 without a number from the gate scene that asks for it (ADR 0150): 39 real avatars take
0.56 ms of CPU and 0.98 ms of GPU at headset resolution (#209, `view ... --offscreen 4128x2208 --frames N`).

## Now

- M1.1 to M1.3 code done (#195 open in M1.3). M1.4 code done, waiting for the owner. M1.5: #180 to #187 and #159 done.
- The December review (`docs/ai/reviews/2026-12-review.md`) reordered Phase 1: ADRs 0149 to 0151, issues #201 to #212.
- Direction (ADRs 0152, 0153): creators compile, the hub checks and signs; spikes #213 (UdonSharp) and #214 (Quest) come
  before Phases 2 and 3 are split; in M1.8, #97 and #109 come first.
- After any change to materials, dynamics or the renderer: `tools/parity.sh --against <last run> <out dir>` (~1 min with
  a warm texture cache). The ADR 0084 table must not regress; Yumeka's rest worst view is 0.1197, 0.0003 under red.
  Last full run: `corpus/local/unity-ref/scores/s175`.
- `X` cycles floor poses (ADR 0119) and the menu has a locomotion page (ADR 0121): tested, never looked at in a window.

## Blockers and needs-user

- **#208: Unity's licence on this PC has lapsed**; no Unity batch run works until the owner refreshes it in the Hub. The
  exporter's dropped-component list is unverified until then.
- **#215**: legal review. Until it is answered, record nothing new from the VRChat SDK's runtime (ADR 0154).
- **#207**: one to three avatar projects as people really wear them, in `corpus/local/worn/`.
- **#174**: headset recheck of #196, #197 and #199 (steps in each issue's last comment); ask when the owner is around.
  Rig: Quest over ALVR into SteamVR, Touch, hand tracking, 120 Hz. #197's guesses to tune: `hands::WRIST_FROM_GRIP` and
  the hand axes. `taro.civpkg` from `corpus/local/unity-glb/Taro.glb` has fingers, `lean` has none. Not checkable on
  this hardware: #168, #172, #175, #177.
- #195 (needs-user once fixed): the owner's only pad is a PS5 DualSense, which gilrs doesn't see.
- #126 (Phase 4, not blocking): register a glTF vendor prefix. #211: the gate before any stranger can join.
- Optional: the power plan parks cores down to 4 % (`CPMINCORES`), so threads on idle cores wake late (ADR 0105).

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-11-30 (49): #187 (ADR 0148) clock sync and the jitter buffer.
- 2026-12-22 (50): project review. `main` had been red unseen for three weeks: fixed, with `tools/ci.sh`. ADRs 0149
  (node limits, batched acks), 0150 (order of Phase 1), 0151 (hub in Rust). Next: #190.
- 2026-12-22 (51): design review: ADRs 0152 (creators compile, hub signs), 0153 (spikes, smaller later phases), 0154 (SDK
  recordings paused). #201 closed. Filed #213 to #216. Next: #190.
