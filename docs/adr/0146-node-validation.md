# 0146: What the node accepts: rates, pose ranges, speeds and drop counters

Status: accepted
Date: 2026-11-30

## Context

Design doc §12 State sync: every message is checked for permissions, rates and sizes on the server; an invalid one
is dropped, never forwarded. §16: strict server validation against exploits through network packets. The protocol
(ADR 0137) already bounds sizes while decoding (16 KiB frames, 128 parameter bytes, 256 acknowledgements per
datagram), and a malformed control frame ends the connection with `Refusal::Protocol`. Missing were rates, value
ranges of poses, a speed limit (#159 builds on it) and counts of what is dropped (#186).

## Decision

1. **Permissions by construction.** A client's player and instance come from its connection and its one join,
   never from a message: a pose datagram names no player, so a client can send only its own pose to its own
   instance. Acknowledgements name players; one naming a player the client is not relayed, or an update the node
   never sent it (`pose::Sender::sent`), is dropped as spoofed.
2. **Rates per connection, token buckets** (`civbb_node::validate`): poses 40/s with a burst of 60 (30 Hz plus
   jitter); acknowledgement entries 40/s per player the instance holds, also the burst (a datagram costs its entry
   count, at least 1); avatar changes a burst of 5, then 1/s. An avatar change over the rate is not dropped but held,
   a newer one replacing it, and sent when a token is back, so others always learn the final avatar. The rate is
   checked before the values, so a flood costs no strikes.
3. **Pose values in range**, checked per update in the connection task on the fields it carries (absent fields hold
   defaults, which pass; the base's passed on arrival): goals and bend points within 8 m of the island origin in
   avatar space, finger values not -128, view pitch within ±90°, gestures 0 to 7, `TrackingType` 0 to 6, `Viseme` 0
   to 14, no flag bit past `ScaleModified`. The fixed reach is a stand-in: the node knows no avatar's proportions
   until it reads manifests (#200, relative reach and eye height).
4. **Root speed**, checked by the instance on the resolved pose before it is kept (`pose::Receiver::peek` /
   `keep`): the root may move `50 m/s × time since the last applied pose + 2 m`. A jump past that spends a
   teleport (3 at once, one per 2 s after), for respawns and teleports the node cannot tell from cheats until it
   holds world state; without one the update is dropped. A speed hack then moves in jumps every 2 s at most.
5. **On violation: drop, never correct.** A dropped pose is not acknowledged, so the client's next deltas build on
   the state the node has; nothing is forwarded. Malformed datagrams and out-of-range poses are strikes: 20 at once,
   one forgiven per second, the 21st ends the connection with `Refusal::Protocol`. Rate, speed, stale and spoofed
   drops are no strikes: bunched or reordered datagrams and leave races cause them in honest clients.
6. **Counters** of dropped messages per reason (`malformed`, `rate`, `range`, `speed`, `stale`, `spoofed`, `busy`
   for a full instance queue), shared atomics read with `Node::dropped()`. Exporting them as metrics comes with the
   node manager (#189).

## Consequences

- `tests/validation.rs` sends oversized, malformed, out-of-range, spoofed, too far and too fast messages and sees each
  counted and none relayed while valid poses pass; 21 strikes end a connection; avatar changes over the rate arrive
  with the newest last.
- The limits are constants. Worlds with vehicles faster than 50 m/s or many teleports need them per world once the
  node knows the world (Phase 2); flight (#159) adds its own check on top.
- The client sends at most one pose per 1/30 s and acknowledges each relayed pose once, so it stays under every
  rate; a change to either must keep it so.
