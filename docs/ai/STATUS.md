# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, the full session log in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`.

**Milestone:** M1.4 OpenXR (https://github.com/yannikwirbs/civbb/milestones).

## Next

#170 (the expression menu in world space in VR, controller ray pointer; needs an ADR: OpenXR quad layer or a
world-space quad in the forward pass). Today the menu draws in window pixels: `menu.rs` (`ExpressionMenu`,
`Pointer`, `stick`) fills `Overlay`, `extract_system` copies it into `Snapshot::overlay`, `civbb_render::overlay`
draws it after the forward pass (STATE.md "Overlay and UI"; with multiview there is no overlay, line ~369). Aim poses
are in `Poses::aims` (play space; `vr::from_play_space`), the trigger pull in `Poses::fingers`, the use button is
`interact`. Owner steps on #174 (now including hand tracking, #169). The floor poses (ADR 0119) and the locomotion
page (ADR 0121) were checked by tests only, never looked at in a window: worth a capture (`view --world`, X, Tab)
when the viewer is next run.

## Now

- **M1.4 started** (2026-11-28): issues #162 to #174 filed; #60 MSAA and multiview (ADR 0120), #158 stick
  navigation of the radial menu, #160 locomotion page in the menu (ADR 0121), #162 `civbb-xr` crate, session and
  `view --xr` cleared frames (ADR 0122; OpenXR loader from `CIVBB_OPENXR_LOADER`), #163 `view --xr` renders the
  viewer in stereo by multiview into the swapchain, paced by `xrWaitFrame` on the simulation thread (ADR 0123), #164
  head and grip poses at the predicted display time into `Trackers`, calibrate button (ADR 0124), #165 VR player:
  sticks, snap or smooth turning, room scale through the world, posture from head height, VR platform values (ADR
  0125), #166 and #176 gestures from trigger, grip and thumb touch, trigger as weight, VR use button (ADR 0126), #167
  late latching: eyes located after the swapchain wait, latency measured (ADR 0127), #168 body trackers by role
  through XR_HTCX_vive_tracker_interaction (ADR 0128), #169 hand tracking to finger muscles over the Gesture layer,
  palms as grips without controllers (ADR 0129).
- **M1.3 code done** (open for #157 only): #141 desktop player (ADR 0106), #142 its platform values (ADR 0107), #143 built-in locomotion
  (ADR 0108: generated muscle-space clips grounded per avatar, proxy substitutes, default Base and Action layers
  merged at load by the viewer only), #152 default Gesture layer (ADR 0109). Emotes are #151 (M1.8).
  #144 test world and character controller (ADR 0110: own capsule controller, Jolt deferred to Phase 2;
  `civbb-client view --world`).
  #145 full-body IK, 3-point (ADR 0111: `civbb_anim::ik`, goals in avatar space on `Island::targets`, desktop
  view pitch shared over chest, neck and head); #146 (ADR 0112: 6- and 10-point goals, FABRIK spine; ADR 0113:
  tracker devices by role, calibration, `Trackers` resource, `view --trackers 3|6|10`). #147 (ADR 0114: eye height
  scales the avatar, speeds and capsule; `Station` component, the test world's bench; world stations are #156).
  #148 (ADR 0115: gilrs pads merged into `Input`, snap or smooth turning, `view --turn`; owner check #157).
  #149 (ADRs 0116, 0117: `civbb-ui` crate, cosmic-text labels from system fonts, radial expression menu on Tab,
  overlay pass in `civbb-render`). #153 (no dev overflow checks for `basisu`), #154 (ADR 0118: capsule height by
  posture), #70 (ADR 0119: floor poses on `civbb/pose`, flight by `WorldRules`; follow-ups #159, #160, #161).
- **Phase 0's gate is passed** (ADR 0084; table of all 13 Unity exports there, every red state after rest
  itemised with a Phase 1 issue). Phase 1 is split into milestones M1.1 to M1.9: M1.1 Native content model (#100)
  first, then ECS client runtime, desktop mode/locomotion/IK, OpenXR, protocol/instance server/nodes, voice,
  minimal hub and join flow, avatar fidelity (#109, #107, #110, #92, #93, #94, #77), Phase 1 gate (#61, #62, #63,
  #104). Milestones without issues get them filed from their design doc sections by the session that starts them.
- **M1.2 started** (ADR 0103): #130 ADR, #131 bevy_ecs world + `Frame` schedule (`civbb_core::schedule`,
  `civbb_client::frame::Runtime`, islands as entities), #132 bevy_tasks pool (rayon gone; bench within 10 %, see
  STATE.md), #133 extract snapshot + render thread (viewer pipelined), #134 package handles, runtime spawn and
  despawn, GPU instances by island (ADR 0104), #135 allocation-free island steps, #136 Tracy zones behind `profile` (code done; the owner checks it with a
  Tracy 0.14.1 server), #137 extract per island on the pool, #139 allocation-free frames on one worker, #140 own fork-join pool (ADR 0105:
  simulation 1.52 to 1.00 ms/frame in the viewer). #138 (freeing GPU ranges, VRAM budget) is in M1.7. M1.1 closed 2026-11-27 (#100; #126 moved to Phase 4).
- **M1.1 (#100) is done**: ADRs 0085 to 0090, design doc §9. Done: #113 to #121 (state table ADR 0095, chain
  outputs, platform values ADR 0096, sync encoding ADR 0098, typed curve targets, native curve units and material
  fields ADR 0099, native actions and `unwritten`, document role and VRM 1.0 bone names, toon features ADR 0100;
  #124 schemas and spec (ADR 0102); #125 per-extension migrations and frozen fixtures; format v36: packages in
  corpus/local need `civbb build` again). #128: build-stage timings and the texture cache
  (ADR 0097).
- Parity rerun after any change to materials, dynamics or the renderer: `tools/parity.sh --against <last run>
  <out dir>` (~1 min with a warm texture cache). The ADR 0084 table must not regress; Yumeka's rest worst view is 0.1197, 0.0003
  under red. Last full run: `corpus/local/unity-ref/scores/s163` (#163): every report byte-identical to s60.
- Session cost: ADRs 0091 and 0092 (2026-11-26). Measured over 9 sessions (`docs/iteration-baseline.md`): $5.5 and
  13.6 M cache-read tokens per closed issue, against $9.2 and 28.1 M before.
- Toolchain: Rust 1.100.0, pinned by `rust-toolchain.toml` (ADR 0045).

## Blockers and needs-user

- #174 (needs-user): headset check; its last six comments are the current steps (#163's stereo frames; #164's head and hands after calibration; #165's walking, turning and room scale; #166's gestures and #176's use button; #168's body trackers, optional; #169's hand tracking). No headset on this
  PC as far as SteamVR sees.
- An untracked `tracy/` folder of Tracy executables sits in the repo root (the owner's, for #136?): not committed;
  delete it or add it to `.gitignore`.
- #157 (needs-user): try a real gamepad in `view --world`, smooth and `--turn snap` (steps in the issue).
- #136 (needs-user): connect a Tracy 0.14.1 profiler to `civbb-client` built with `--features profile` and post a
  screenshot (steps in the issue).
- Optional, from #140: this PC's power plan parks cores down to 4 % (`CPMINCORES`), so threads on idle cores wake
  late; the engine copes (ADR 0105), but timings depend on the plan.
- #126 (needs-user, Phase 4, not blocking): register a glTF vendor prefix (`CIVBB_` is provisional until the final name, D9).

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-11-28 (34): #167 closed (ADR 0127): `Headset<S: Swapchain>` locates the eyes after acquiring, submits the
  poses drawn with; `render_thread::Pace` carries the head's sample time; `Summary::latency_ms`, printed by
  `view --xr`. Fake-swapchain test; measured sampled-to-submit 0.35/0.67 ms against located-to-submit 0.21/0.41 ms
  (1/100 copies, STATE.md). Owner steps on #174. Next: #168.
- 2026-11-28 (35): #168 closed (ADR 0128): XR_HTCX_vive_tracker_interaction enabled when offered (`Xr::trackers`),
  a `tracker` pose action per role (`civbb_xr::TRACKERS`) into `Poses::trackers`, mapped by `vr_system` to Hips to
  RightKnee. Test: 6 and 10 points through `HeadsetPoses` calibrate and the hips and feet reach their goals. Owner
  steps on #174 (optional). Next: #169.
- 2026-11-28 (36): #169 closed (ADR 0129): XR_EXT_hand_tracking enabled when offered and supported (`Xr::hands`),
  26 joints per hand into `Poses::hands`; `civbb_client::hands` maps them to Unity's 20 finger muscles per hand
  (default ranges), curled fingers and the pull; `ik::Targets::fingers` (from `Trackers::fingers`) written over the
  animated fingers by `Rig::write_fingers` where the fingers' source is tracking; palms stand in for grips. Tests in
  `tests/hands.rs`. Owner steps on #174. Next: #170.
