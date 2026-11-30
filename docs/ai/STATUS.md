# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, the full session log in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`.

**Milestone:** M1.5 Protocol, instance server and nodes (https://github.com/yannikwirbs/civbb/milestones); M1.4 is
open for the owner's headset recheck (#174) of its follow-ups #196 to #199, all code done.

## Next

#188 (M1.5). All M1.4 follow-ups are code done and wait for the owner's headset recheck under #174: #196, #197,
#199 (labelled needs-user, check steps in each issue's last comment); ask for it when the owner is around, it
closes them and #174. #197: the grip-to-wrist offset (`hands::WRIST_FROM_GRIP`, 6 cm towards the arm, 2 cm towards
the back) and the hand axes from the rest skeleton are the guesses to tune from the report. #198 closed as not a
bug: one-handed mode stays ADR 0131's locomotion mode (only the other stick is silent; the other controller keeps its
hand and buttons), the owner had expected more. #196 (ADR 0145): the ray is
drawn from the simulation's aim; if it lags the controller, re-locate the aim with the eyes. The owner's rig: Quest
over ALVR into SteamVR, Touch, hand tracking through ALVR, 120 Hz. For headset rechecks, `taro.civpkg` built from
`corpus/local/unity-glb/Taro.glb` has fingers (`lean` has none; `compress` takes ~3 min).

M1.5: #188 (interest management: per-pair rates in `crates/node/src/instance.rs`, where each receiver's
`relays` sender re-encodes the newest pose; a skipped state needs no change to deltas, since bases are per receiver
acknowledgements), then #189, #190. #187 is done (ADR 0148): remote players play through a jitter buffer
(`crates/client/src/net/buffer.rs`) whose delay follows the measured need on its own, so 15 or 5 Hz relays just
raise it (5 Hz: about 200 ms + transit); keep relaying each pose's `time` unchanged. Pose datagrams are now 153 B
full 10-point, 46 desktop (ADR 0148), the numbers #188's bandwidth estimate starts from. #187 was checked by tests
only (simulated network and two runtimes over a loopback node), not in two viewer windows. #200 (M1.7):
reach, eye height and params length against the avatar's manifest. #191 is in M1.7, #192 and #193 in Phase 3,
#194 in Phase 4. Two viewers on one PC: `civbb-node serve --listen 127.0.0.1:7777 --flight --cert
<dir>/node.der` (`--flight`: the test world flies; without it the node drops flying), then `civbb-client view <pkg> --key <key> --world --connect localhost:7777
--cert <dir>/node.der --cache <dir>/cache` (and `--avatar lean` with the same `--key` and `--cache` for the
second; `--trackers 10` gives scripted motion). The floor poses (ADR 0119) and the locomotion page (ADR 0121)
were checked by tests only, never looked at in a window.

## Now

- **M1.4 follow-ups** (2026-11-30): #196 (ADR 0145), #197 (ADR 0144), #199 code done (#198 not a bug), awaiting the owner's
  headset recheck.
- **M1.5** (2026-11-30): #187 clock sync by pings and the adaptive jitter buffer (ADR 0148: sample times on
  poses, 100 ms floor, per-type interpolation, teleports step). #186 node validation (ADR 0146: rate buckets, pose ranges, speed with a teleport budget,
  spoofed acks, strikes, `Node::dropped()` counters), #159 flight check (ADR 0147: climb bound, `serve --flight`).
- **M1.5 started** (2026-11-29): issues #180 to #194 filed from design doc §12 and §12b (#191 to M1.7, #192 and
  #193 to Phase 3, #194 to Phase 4). #185 avatar ids and the join snapshot (ADR 0141), #184 remote players:
  islands driven by the network, packages by content id, `view --cache` (ADR 0142). #180 `civbb-protocol`: bounded canonical codec, framing, version negotiation,
  fuzz target `protocol_decode` (ADR 0137, spec `docs/spec/protocol.md`); #181 `civbb-node`: QUIC node, actor per
  instance, dev certificates, `civbb-node serve` (ADR 0138); #182 pose message: quantised `Pose`, field-delta
  `Update`s against acknowledged states, re-encoded per receiver by the node (ADR 0139: 149 B full 10-point, 118
  moving, 53 3-point, 42 desktop). #183 client network thread (ADR 0140): `net::Link` on its own Tokio thread,
  bounded try-only queues, `Network` resource and a 30 Hz system in `NetworkApply`, `view --connect`.
- **M1.4 started** (2026-11-28): issues #162 to #174 filed; #60 MSAA and multiview (ADR 0120), #158 stick
  navigation of the radial menu, #160 locomotion page in the menu (ADR 0121), #162 `civbb-xr` crate, session and
  `view --xr` cleared frames (ADR 0122; OpenXR loader from `CIVBB_OPENXR_LOADER`), #163 `view --xr` renders the
  viewer in stereo by multiview into the swapchain, paced by `xrWaitFrame` on the simulation thread (ADR 0123), #164
  head and grip poses at the predicted display time into `Trackers`, calibrate button (ADR 0124), #165 VR player:
  sticks, snap or smooth turning, room scale through the world, posture from head height, VR platform values (ADR
  0125), #166 and #176 gestures from trigger, grip and thumb touch, trigger as weight, VR use button (ADR 0126), #167
  late latching: eyes located after the swapchain wait, latency measured (ADR 0127), #168 body trackers by role
  through XR_HTCX_vive_tracker_interaction (ADR 0128), #169 hand tracking to finger muscles over the Gesture layer,
  palms as grips without controllers (ADR 0129), #170 the expression menu on a panel in VR, controller ray, overlay
  matrices per view (ADR 0130; Vive binding #177), #171 comfort vignette fixed to the eyes, seated and one-handed VR modes
  (ADR 0131), #172 face and eye tracking to VRCFaceTracking's Unified Expressions parameters (ADR 0132; runtime
  blinking and eye look are #178), #173 controller haptics: a vibration action per hand, the VR menu ticks on hover
  and pulses on press (ADR 0133), #175 depth submitted through XR_KHR_composition_layer_depth, the forward pass's
  depth kept or resolved from sample zero (ADR 0134), #177 the Vive's left menu button: short press menu, 1 s hold
  calibrates (ADR 0135), #179 built-in hand receivers on the player's island pulse on another avatar's touch (ADR
  0136). **M1.4 code done** (2026-11-29).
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
  under red. Last full run: `corpus/local/unity-ref/scores/s175` (#175): every report byte-identical to s163.
- Session cost: ADRs 0091 and 0092 (2026-11-26). Measured over 9 sessions (`docs/iteration-baseline.md`): $5.5 and
  13.6 M cache-read tokens per closed issue, against $9.2 and 28.1 M before.
- Toolchain: Rust 1.100.0, pinned by `rust-toolchain.toml` (ADR 0045).

## Blockers and needs-user

- #174 (needs-user): checked by the owner 2026-11-29 (Quest over ALVR; 0 missed frames at 120 Hz); stays open for a
  recheck of #196, #197 and #199 (code done 2026-11-30, each labelled needs-user with steps). Not checkable on the owner's hardware: #168, #172, #177, #175 (ALVR's own
  reprojection).
- #195 (needs-user once fixed): the owner's only pad is a PS5 DualSense, which gilrs doesn't see; #157 closed.
- Optional, from #140: this PC's power plan parks cores down to 4 % (`CPMINCORES`), so threads on idle cores wake
  late; the engine copes (ADR 0105), but timings depend on the plan.
- #126 (needs-user, Phase 4, not blocking): register a glTF vendor prefix (`CIVBB_` is provisional until the final name, D9).

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-11-30 (47): #196 (ADR 0145): overlay vertices get a depth along the matrix's third column; the VR menu
  draws the pointing hand's ray (to the hit, or 1 m fading) and a dot at the hit. needs-user (headset). Next: #186.
- 2026-11-30 (48): #186 (ADR 0146): the node validates client messages (rate buckets, pose ranges, speed with a
  teleport budget, spoofed acks, strikes end a connection, drop counters). #159 (ADR 0147): climbing past walking
  and jumping is dropped unless `serve --flight`. Filed #200. Next: #187.
- 2026-11-30 (49): #187 (ADR 0148): `Ping`/`Pong` clock sync (before the join, then 1/s, shortest round trip of
  16), pose datagrams carry the sender's sample time, per-player jitter buffer (95th percentile of needs + 10 ms,
  100 ms to 1 s, slewed), per-type interpolation, 100 ms extrapolation, teleports step. Next: #188.
