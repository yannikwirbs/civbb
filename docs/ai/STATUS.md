# Status

Read at the start of every session; update at the end. Keep it short: the queue lives in GitHub issues, what
exists in `STATE.md`, the full session log in `SESSIONS.md`, superseded ADRs in `docs/adr/README.md`.

**Milestone:** M1.5 Protocol, instance server and nodes (https://github.com/yannikwirbs/civbb/milestones); M1.4's code
is done (open for #174, needs-user).

## Next

#184 (remote players). M1.5's issues are #180 to #190 plus #159 (take #159 after #186); #191 is in M1.7, #192 and
#193 in Phase 3, #194 in Phase 4. Done: #180 protocol crate, #181 node, #182 pose message, #183 network thread
(ADR 0140). For #184: `Network::players` already holds each other player's newest full `Pose` (the network thread
applies deltas and acks); unpack `params` with `Entry::decode` in the bit order of `net::pose::pack` (owner-synced
entries, table order, each `sync_bits`, LSB first) and map `Platform` back to platform values (inverse of
`net::pose::platform`). Nothing on the wire says which avatar a player wears yet: #184 needs a package hash per
player, which belongs in the join snapshot and avatar-change message of #185 (protocol version stays 1 until a
release; extend `ServerControl::PlayerJoined` or add a message, with golden bytes). Decide that order first (an
ADR), maybe take #185's message part before #184. Two viewers on one PC: `civbb-node serve --listen
127.0.0.1:7777 --cert target/scratch/node.der`, then `civbb-client view --avatar lean --world --connect
localhost:7777 --cert target/scratch/node.der` twice. The floor poses (ADR 0119) and the locomotion page (ADR 0121)
were checked by tests only, never looked at in a window: worth a capture (`view --world`, X, Tab).

## Now

- **M1.5 started** (2026-11-29): issues #180 to #194 filed from design doc §12 and §12b (#191 to M1.7, #192 and
  #193 to Phase 3, #194 to Phase 4). #180 `civbb-protocol`: bounded canonical codec, framing, version negotiation,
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

- #174 (needs-user): headset check; its comments from #163 on are the current steps (#163's stereo frames; #164's head and hands after calibration; #165's walking, turning and room scale; #166's gestures and #176's use button; #168's body trackers, optional; #169's hand tracking; #170's menu; #171's comfort modes; #172's face and eye tracking, optional; #173's menu haptics; #175's depth for reprojection; #177's Vive menu button; #179's touch on the hands). No headset on this
  PC as far as SteamVR sees.
- #157 (needs-user): try a real gamepad in `view --world`, smooth and `--turn snap` (steps in the issue).
- #136 (needs-user): connect a Tracy 0.14.1 profiler to `civbb-client` built with `--features profile` and post a
  screenshot (steps in the issue).
- Optional, from #140: this PC's power plan parks cores down to 4 % (`CPMINCORES`), so threads on idle cores wake
  late; the engine copes (ADR 0105), but timings depend on the plan.
- #126 (needs-user, Phase 4, not blocking): register a glTF vendor prefix (`CIVBB_` is provisional until the final name, D9).

## Last sessions

The newest three; `SESSIONS.md` has them all.

- 2026-11-29 (41): #175 closed (ADR 0134): xr depth swapchain (D32, 2 layers) and an `XrCompositionLayerDepthInfoKHR`
  per view (nearZ +inf, farZ near); `Forward::add(.., depth, ..)` draws or resolves sample zero into it; depth layout
  DEPTH_STENCIL_ATTACHMENT_OPTIMAL. Parity s175 byte-identical to s163. #177 closed (ADR 0135): Vive's shared left
  menu button (`Hold`). #179 closed (ADR 0136): hand receivers, `touch_system`. Owner steps on #174. Next: M1.5.
- 2026-11-29 (42): M1.5 started: #180 to #194 filed. #180 closed (ADR 0137): `civbb-protocol`, hand-written bounded
  canonical codec (decode then encode gives the input back; fuzzed 2.9 M runs clean). #181 closed (ADR 0138):
  `civbb-node`, tokio + quinn, actor per instance, loopback tests. #182 closed (ADR 0139): `pose` module, deltas and
  acks on both legs through the node. Next: #183.
- 2026-11-29 (43): #183 closed (ADR 0140): client `net` (`Link` thread on current-thread Tokio + quinn,
  bounded try-only queues, `Network` resource, `network_system` in `NetworkApply` at 30 Hz, `net::pose::of`/`pack`),
  `view --connect`; view.rs split (`texture.rs`). 60 of 60 poses relayed in 2 s, frame median within noise. Next: #184.
