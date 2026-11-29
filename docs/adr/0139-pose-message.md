# 0139: The pose message: quantisation, field deltas and acknowledgements

Status: accepted
Date: 2026-11-29

## Context

Design doc §12 State sync: the avatar pose is owned by the client and sent as IK targets plus synced parameters at
30 Hz, quantised and delta-compressed against the last acknowledged state; §12 Bandwidth estimate assumes about
100 bytes per update. ADR 0137 made the pose payload opaque until this issue (#182); ADR 0129 left tracked fingers
local until this milestone decided; ADR 0098 makes `Entry::encode` the one encoding of synced values, which the
protocol (a leaf crate) can only carry as bytes. The node holds the authoritative state and decides how often each
receiver hears each sender (§12), so deltas cannot run end to end between clients.

## Decision

1. **`civbb_protocol::pose::Pose` is the quantised state**, in integers only, so states compare exactly and every
   encoding is canonical: root as world metres × 1024 in `i32`s (about 1 mm, ±2,097 km); heading `u16`; seven
   goals (head, hands, hips, chest, feet: `civbb_anim::ik::Targets`' goals) as avatar-space points (× 2048 in
   `i16`s: about 0.5 mm, ±16 m) with smallest-three rotations in 32 bits (worst error measured 0.23°); four bend
   points (elbows, knees); the view pitch; tracked fingers; the platform values others need (gestures and weights,
   velocity, `AngularY`, upright, eye height, tracking type, viseme, voice and seven flags, ADR 0096 names); and the
   synced parameter codes as up to 128 bytes, packed by the client in the package's synced order.
2. **Fingers ride along** when tracked (two optional 20-byte fields, muscles × 127), superseding ADR 0129's "local
   only": remote hands then match, as VRChat shows tracked fingers to others. Absent when not tracked, so they cost
   nothing otherwise.
3. **Field deltas.** An `Update` has a sequence number, `back` (how many updates before it its base is; 0 is a full
   state), a bit per field it carries (`changed`) and a bit per optional field holding a value (`present`, only for
   changed fields). Unchanged fields are omitted; changed ones are sent whole. Arithmetic deltas of moving values
   were not worth it: a hand at 1 m/s moves 68 position steps between updates, still two bytes.
4. **Histories and acknowledgements.** `pose::Sender` bases each update on the newest acknowledged state still
   among its last 64 (about two seconds), else sends a full state; an older acknowledgement never moves the base
   back. `pose::Receiver` keeps its last 64 applied states, drops updates not newer than its newest or whose base
   it lost, and the caller acknowledges only updates it applied. Sequence numbers wrap (`pose::newer`).
5. **Two legs through the node.** A client's `ClientDatagram::Pose` is applied by the node, which answers
   `ServerDatagram::Ack`; for each receiver the node keeps a `pose::Sender` per other player and re-encodes the
   applied pose against what that receiver acknowledged (`ClientDatagram::Ack`, up to 256 per datagram). This
   supersedes ADR 0138 point 3's "a pose is encoded once per sender and the same bytes go to every receiver": the
   encoding is per pair, which interest management (#188) needs anyway (a receiver hearing a sender at 5 Hz skips
   states the others get).

## Consequences

- Measured sizes of a server pose datagram (`tests/pose.rs`, `sizes_against_the_bandwidth_estimate`): 10-point
  full state 149 bytes, 10-point moving 118, 3-point moving 53, desktop player walking 42 (with an 8-byte parameter
  block unchanged). The design doc's ~100 bytes holds for 3-point and desktop players; a full-body player is about
  20 % over. The load test (#190) checks the instance totals; finer quantisation of goal positions relative to the
  head or arithmetic deltas are the levers if it matters.
- The node now decodes every pose: validation (#186) checks the applied `Pose`, the join snapshot (#185) sends each
  player's newest state as a full update, and the per-pair senders are where interest management throttles.
- The client (#183) builds `Pose` from `Island::targets`, its platform values and synced entries, and the remote
  side (#184) maps it back; the parameter packing order is the package's synced entries in table order.
