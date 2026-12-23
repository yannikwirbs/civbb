# 0175: A trickle past the congestion window while nothing is acknowledged

Status: accepted
Date: 2026-12-23

## Context

When a client's line loses everything for seconds, the node's congestion window for it fills with packets that are never
acknowledged (#240). QUIC then sends only probes, at intervals that double, so the player heard and saw nobody for up to as long
again after the line worked. ADR 0171 gave the client a constant window against the same; the node sends up to 200 kB/s to a
player and must slow down for a slow line.

What quinn 0.11 allows: a `Controller` sets the window and hears of packets sent, acknowledged and lost. It does not see the
probe timer, packets received, or, before losses are cleared, how much is really in flight. While the window is full and
datagrams wait, quinn sends nothing at all, not even acknowledgements.

## Decision

1. **Cubic stays, and its window grows by two packets for every 200 ms without an acknowledgement**
   (`congestion::Trickle`). These carry what waits in the queue. The first to arrive is acknowledged, quinn clears the older ones
   as lost, and Cubic's window alone counts again.
2. **At most 50 steps,** the 10 s after which a silent client is dropped. A client that vanished or never acknowledges gets
   at most 14.5 kB/s more than Cubic allows, and 145 kB in all, however long it stays.
3. **A step is counted when something is sent,** so time in which nothing was sent is not made up for in a burst.
4. **An acknowledgement takes back only the steps from before its packet was sent.** The first one after a stall is often of a
   packet from before it. It clears nothing, and as a round trip of seconds it puts QUIC's next probe seconds away: taking all
   steps back on it left the player deaf in about half of the 4 s cases.

Not chosen: opening the window when the client is heard again. It needs a channel between the connection's task and the
controller, and would save only the trickle's few packets to those who vanished.

## Consequences

- `crates/client/tests/stall.rs`, the listener's line: lost for 1.3, 2 and 4 s and three times in a row, the talker is heard again
  40 to 160 ms after the line works. Held packets were no problem and stay so.
- `a_slow_receiver_loses_poses_before_voice` gives the same numbers as before (186 to 191 of 200 voice frames).
- `quinn-proto` is a direct dependency, as quinn does not export the type of the round trip a controller is given.
- Supersedes the last consequence of ADR 0171.
