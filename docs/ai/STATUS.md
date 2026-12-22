# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, what each session did in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`. No history here.

**Milestone:** M1.6 Voice (https://github.com/yannikwirbs/civbb/milestones); M1.4 is open for the owner's headset
recheck (#174) only.

## Next

Either `/continue` with #222, or `/sprint` (ADR 0160, set up but never run) with #222 and #51 as the first two workers
(ADR numbers 0161 and 0162). #51's worker also does the export half of #226 (its comment says why); playback stays in
#226. #223 to #225 need #222 first; #200 suits a third worker. A fresh `target/debug` is 12 GB (one per worktree).

#222 (voice from microphone to speaker), then M1.6 in order (#223 to #226, #227 when a session has room). Its pieces are
there: `civbb-audio` (ADR 0158) and voice datagrams through the node (ADR 0159). It decides where Opus is decoded (the
callback may not allocate or wait) and adds libopus, a native dependency: read LESSONS-parsers.md and check both Linux CI
jobs and the fuzz build. `net/link.rs` drops `ServerDatagram::Voice` until then.

Never tried live: changing Windows' default output while sound plays (the output thread should move to the new device within
a moment). The test tone is too short for it; try it once #222 plays voices, with the owner.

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
  Last full run: `corpus/local/unity-ref/scores/s175`.
- `X` cycles floor poses (ADR 0119) and the menu has a locomotion page (ADR 0121): tested, never looked at in a window.

## Blockers and needs-user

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

- 2026-12-22 (53): M1.5 closed. #190 load test, #188 interest management on a 60 Hz tick (ADR 0156: 80 players 26 to
  10.5 MB/s, 3.8 to under 0.4 cores), #189 node manager (ADR 0157). Filed #219 to #226. Next: #202's first half, #220.
- 2026-12-22 (54): #202's first half done (`view --walk`). #220 closed: `civbb-audio` (ADR 0158), `view --tone`. #221
  closed: voice datagrams, the nearest 12 within 25 m (ADR 0159). Filed #227. Next: #222.
- 2026-12-23 (55): `/sprint` set up (ADR 0160), no sprint run yet. The node's admin client no longer has its connection
  reset on a refusal (a flaky test). Next: #222, alone or as a sprint with #51.
