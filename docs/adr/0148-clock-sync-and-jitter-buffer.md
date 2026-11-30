# 0148: Server clock sync and the adaptive jitter buffer

Status: accepted
Date: 2026-11-30

## Context

Design doc §12 State sync, Timing: clients sync to the server clock and play remote state through an adaptive
jitter buffer with a target of about 100 ms. Until #187 a remote island applied the newest pose each frame
(ADR 0142), so motion stepped at 30 Hz and every network hiccup showed. The doc leaves open how the clock is
estimated, what the delay adapts to, and how each part of a pose (ADR 0139) is interpolated.

## Decision

1. **Server time** is the node's monotonic clock in microseconds since it started (`civbb_node::Clock`). Control
   messages carry it whole (`u64`); pose datagrams carry its low 32 bits (`u32`, wraps after 71 minutes), which a
   receiver expands to the full time nearest its own estimate of now (`net::clock::expand`).
2. **Clock sync by pings on the control stream.** `ClientControl::Ping { time }` with the client's own clock,
   answered at once by `ServerControl::Pong { time, server }`. The offset of a pong is `server − (sent + received) / 2`;
   the client uses the offset of the pong with the shortest round trip among its last 16 (`net::clock::Estimator`),
   which is the one queueing skewed least. The client pings once between `Welcome` and `Join`, so its clock is synced
   before it sends or receives any pose, then once a second. The node answers 5 pings at once and 2 per second after
   (more are dropped and counted as `Rate`).
3. **Poses carry the sender's sample time.** `ClientDatagram::Pose { time, update }`: the server time (as the client
   estimates it) when the simulation handed the pose to the network thread. The node relays it unchanged in
   `ServerDatagram::Pose { player, time, update }` and keeps each player's newest for the join snapshot
   (`PlayerJoined`'s pose is `(time, update)`). It drops, as out of range, a pose whose time is more than 1 s from its
   clock. Sample times rather than node arrival times, so the sender's upload jitter is taken out too.
4. **The jitter buffer** (`net::buffer::Buffer`, one per remote player) keeps up to 64 poses by time and plays at
   `now − delay`, interpolating between the poses around that time. Past the newest pose it extrapolates from the
   last two for at most 100 ms, then holds. A pose not newer than the newest is dropped. Two poses whose roots are
   further apart than 50 m/s × their interval + 2 m (the node's speed limit) are a teleport: playback steps at the
   later pose's time instead of sliding.
5. **Delay rules.** For each pose that arrives after another, its *need* is its arrival time minus the previous
   pose's sample time: the delay that would have let playback interpolate towards it the whole time. The target is
   the 95th percentile of the last 64 needs (about 2 s) plus 10 ms, clamped to 100 ms to 1 s. 100 ms is the floor,
   the design doc's figure, so on a LAN the delay sits at 100 ms; worse networks raise it. The delay moves
   towards the target at 0.2 s per second when growing (playback at 80 % speed) and 0.05 s per second when shrinking
   (105 %), so playback never jumps. During the first 30 needs it takes the target directly.
6. **Interpolation per type.** Root, goal and bend points, view pitch, finger muscles, gesture weights, velocity,
   angular speed, upright, eye height and voice blend linearly; goal rotations by normalised lerp along the shorter
   arc; heading along the shorter way round. Gestures, tracking type, viseme and flags step at the later pose's time,
   as does a goal, bend or hand present on one side only. Synced parameters: floats blend, bools, ints and triggers
   step (`net::remote::blend`); parameters are never extrapolated.
7. **Version 1 is changed in place.** No client or node speaking it was ever released, so the new messages and the
   time fields join version 1 rather than starting version 2 and ADR 0137's two-version machinery. That rule applies
   from the first public release.

## Consequences

- Measured in `crates/client/tests/jitter.rs` (sender at 30 Hz on 90 Hz frames, receiver at 90 Hz, after the first
  second of each stretch):

  | Network (one-way, jitter, loss) | Delay settles at | Error max | Error mean | Frames past newest |
  | --- | --- | --- | --- | --- |
  | 1 ms, 0 to 2 ms, 0 % | 100 ms | 1.5 mm | 0.62 mm | 0 % |
  | 40 ms, 0 to 40 ms, 5 % | 148 ms | 5.5 mm | 0.69 mm | 1.1 % |
  | 80 ms, 0 to 150 ms, 10 % | 261 ms | 14.7 mm | 1.85 mm | 1.5 % |
  | back to 1 ms, 0 to 2 ms, 0 % | 100 ms | 1.4 mm | 0.56 mm | 0 % |

  Errors are against the sent motion (walking at 1.5 m/s while swaying ±0.5 m at 0.5 Hz) at the playback time. The
  clock estimate with 20 ms legs and occasional 60 ms queueing is off by 1.8 ms.
- Pose datagrams grow by 4 bytes: ADR 0139's sizes become 153 (10-point full), 122 (moving), 57 (3-point) and 46
  (desktop) bytes.
- Remote players are shown at least 100 ms late; interest management (#188) sending at 15 or 5 Hz raises the need
  by the longer interval, and the delay follows on its own.
- A client whose clock is off by more than 1 s (it would have to miss every pong) has its poses dropped; the
  node does not otherwise check that a client's times are monotonic or plausible, the receiving buffers drop
  times that go backwards.
- Voice (M1.6) gets its own buffer with the same clock; this one is for poses.
