# 0156: Interest management: rates by distance, sent on a 60 Hz tick

Status: accepted
Date: 2026-12-22

## Context

Design doc §12: the server sends each receiver updates from each sender at 30, 15 or 5 Hz depending on distance,
visibility, friendship and who is speaking. Until #188 the node relayed every pose to everyone as it arrived. The load
test (#190, `docs/load-test.md`) measured what that costs for 80 players: 191,000 packets a second with one pose each,
26.1 MB/s, 3.8 cores. The estimate is 9.5 MB/s. ADR 0150 point 4 asked for a tick per instance.

## Decision

1. **The instance sends on a tick** of 60 Hz (`interest::TICK`): for each receiver all due poses at once, which QUIC
   packs about twelve to a packet. An instance with nothing to send does not tick. Ticks are counted by the clock, so
   coarse timers (15.6 ms on Windows) don't stretch the rates.
2. **60 Hz, not 30.** Clients sample at 30 Hz with their own phase and jitter; at a 30 Hz tick two poses of a sender
   whose phase lies near the tick's share one tick and one is lost. Measured with 80 players, 30 against 60 Hz: 10,754
   against 10,349 packets/s, 0.42 against 0.38 cores (noise), median latency 17.5 against 12.7 ms.
3. **Bands by the distance between the two roots:** up to 10 m every pose, up to 25 m 15 Hz, past that 5 Hz. Linear
   interpolation of a hand swaying ±0.3 m at 1 Hz is off by at most 7 mm at 15 Hz and 59 mm at 5 Hz: 0.04° and 0.14°
   seen from the bands' near edges, about one and three pixels of a headset.
4. **Hysteresis:** a rate drops only 15 % past a band's edge (11.5 m, 28.75 m) and rises at the edge itself.
5. **Slots:** a pair at 15 or 5 Hz sends in every 4th or 12th tick, offset by the sum of the two player ids, so a
   receiver's slow senders spread evenly over the ticks. An update sent late does not move the next slot.
6. **The node acknowledges on the tick too**, the newest applied pose per player, in the same packets. This changes
   ADR 0139 point 5, where each pose was answered.
7. A receiver that has sent no pose yet hears everyone at the full rate.

Deltas need nothing: bases are per pair (ADR 0139), and 64 states last 13 s at 5 Hz.

## Consequences

- 80 players in groups 8 m apart: 10.5 MB/s (from 26.1), 10,300 packets/s (from 191,000), 0.38 cores (from 3.8), 18.9
  poses per second and pair. A crowd within 10 m stays at 30 Hz: 16.6 MB/s, 0.58 cores. #219 caps that by rank.
- The tick adds 8 ms on average at the full rate and up to about 35 ms in the slow bands. The jitter buffer (ADR 0148)
  follows the longer intervals by itself. Simulated (`crates/client/tests/jitter.rs`, 20 to 47 ms one way, a walk with
  a ±0.5 m sway): delay 100, 122 and 256 ms at 30, 15 and 5 Hz, largest error 1.5, 3.1 and 26 mm; in the second after
  crossing into the 5 Hz band 62 mm, seen from over 25 m.
- Distance ignores size: an avatar scaled to 10 m drops to 5 Hz at the same distance as anyone. Dividing by the eye
  height is a one-line change in `instance::relay` if it shows.
- Visibility, friendship (M1.7) and speaking (M1.6) become inputs of `interest::Rate::at`.
