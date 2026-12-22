# Load test of a full instance

What one instance costs a node (#190), against design doc §12's estimate for 80 players: about 9.5 MB/s of egress.

## Method

`cargo bench -p civbb-node --bench load -- --players 20,40,80 --seconds 10` (`crates/node/benches/load.rs`):

- A `civbb-node` process and, in a second process on the same PC, the players, each with its own socket and QUIC
  connection over loopback. No packet loss and no bandwidth limit; the generator competes with the node for cores.
- Every player sends a pose and an acknowledgement at 30 Hz, the players evenly spread over the period. All move all
  the time (no idle players): of five, one has 10-point tracking, two have a headset and controllers, two are on
  desktop; 64 synced bits. Groups of five stand in a square grid 8 m apart.
- 4 s of warm-up, then 10 s measured. Packets and bytes are counted by the players' QUIC stacks, plus 28 B of IPv4 and
  UDP headers each. CPU is the node process's CPU time over wall time.
- Latency runs from the sender's sampling to the receiver's decoding, so it includes the generator's own share.

Measured on the reference PC (i5-12600K, Windows 11). Run it with nothing else running.

## Results

### 2026-12-22, every pose relayed at once (before #188)

| Players | Poses/s per pair | B per pose | Packets/s out | Poses per packet | Payload MB/s | Out MB/s | In MB/s | CPU cores | CPU ms per 1/30 s | Latency ms p50 / p95 / p99 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 20 | 30.0 | 80 | 12,001 | 1.0 | 0.91 | 1.60 | 0.52 | 0.25 | 8.4 | 0.15 / 0.25 / 0.35 |
| 40 | 30.0 | 80 | 47,960 | 1.0 | 3.74 | 6.48 | 1.91 | 1.14 | 38.1 | 0.20 / 0.34 / 0.43 |
| 80 | 30.0 | 80 | 191,291 | 1.0 | 15.15 | 26.08 | 7.38 | 3.78 | 125.9 | 0.45 / 0.79 / 1.00 |

Against the estimate: a pose is smaller than assumed (80 B, not 100), but every one is sent (30 per second and pair,
not 15) in a packet of its own, whose headers add 56 B. Egress is 2.7 times the estimate, and at 3.8 cores per full
instance a server hosts a few of them, not dozens. #188 addresses both.
