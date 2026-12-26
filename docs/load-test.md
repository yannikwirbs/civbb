# Load test of a full instance

What one instance costs a node (#190), against design doc §12's estimate for 80 players: about 9.5 MB/s of egress.

## Method

`cargo bench -p civbb-node --bench load -- --players 20,40,80 --seconds 10` (`crates/node/benches/load.rs`):

- A `civbb-node` process and, in a second process on the same PC, the players, each with its own socket and QUIC
  connection over loopback. No packet loss and no bandwidth limit; the generator competes with the node for cores.
- Every player sends a pose and an acknowledgement at 30 Hz, the players evenly spread over the period. All move all
  the time (no idle players): of five, one has 10-point tracking, two have a headset and controllers, two are on
  desktop; 64 synced bits. Groups of five stand in a square grid 8 m apart
  (`--spacing 2` makes it one crowd, everybody within about 10 m).
- 4 s of warm-up, then 6 to 10 s measured. Packets and bytes are counted by the players' QUIC stacks, plus 28 B of IPv4 and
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

### 2026-12-22, rates by distance on a 60 Hz tick (#188, ADR 0156)

| Players | Poses/s per pair | B per pose | Packets/s out | Poses per packet | Payload MB/s | Out MB/s | In MB/s | CPU cores | CPU ms per 1/30 s | Latency ms p50 / p95 / p99 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 20 | 27.3 | 80 | 1,233 | 8.4 | 0.83 | 0.94 | 0.17 | 0.05 | 1.6 | 9.8 / 18.2 / 30.5 |
| 40 | 22.5 | 80 | 2,839 | 12.3 | 2.80 | 3.08 | 0.42 | 0.18 | 5.8 | 10.7 / 29.3 / 33.1 |
| 80 | 18.9 | 80 | 10,349 | 11.6 | 9.57 | 10.51 | 1.24 | 0.38 | 12.7 | 12.7 / 31.2 / 33.9 |
| 80, one crowd | 30.0 | 80 | 15,606 | 12.1 | 15.15 | 16.56 | 1.55 | 0.58 | 19.3 | 10.0 / 17.6 / 19.0 |

Against the estimate: the spread-out instance is 11 % over (18.9 updates per second and pair instead of 15, at 80 B
instead of 100, plus 10 % of headers), which is close enough. A crowd is 74 % over: #219 caps it. The latency is the wait for
the tick and, for far senders, for their slot.

### 2026-12-22, with voice (#221, ADR 0159)

`--players 80 --seconds 8 --speakers N`: N players, spread over the groups, each send an 80-byte frame every 20 ms.

| Speakers | Heard per player | Poses/s per pair | Packets/s out | Out MB/s | In MB/s | CPU cores | Voice latency ms p50 / p95 / p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | 0 | 18.9 | 10,309 | 10.51 | 1.23 | 0.55 | |
| 8 | 7.3 | 19.8 | 39,924 | 15.68 | 2.17 | 1.21 | 0.38 / 2.44 / 6.03 |
| 80 | 12.0 | 18.9 | 51,726 | 17.25 | 2.92 | 1.64 | 0.22 / 2.43 / 8.62 |
| 80, one crowd | 12.0 | 29.9 | 58,309 | 23.32 | 3.23 | 1.67 | 0.23 / 9.04 / 19.13 |

The CPU without voice reads higher than in the table above (0.38), so compare within this one. In one of five runs with
speakers a player was disconnected ("timed out"); not reproduced in the next three, see #227.

Per server, before voice: at 0.4 to 0.6 cores a ten-core machine has the CPU for about 17 to 26 full instances, but one
Gbit/s of uplink fills after 7 (crowds) to 11 (spread out). Bandwidth is the limit, not CPU.

### 2026-12-25, after join tokens (#274, ADR 0204)

`--seconds 8`; the node without a hub.

| Players | Poses/s per pair | Packets/s out | Out MB/s | In MB/s | CPU cores | Latency ms p50 / p95 / p99 |
| --- | --- | --- | --- | --- | --- | --- |
| 20 | 27.2 | 1,228 | 0.94 | 0.17 | 0.05 | 9.4 / 18.3 / 31.6 |
| 40 | 22.5 | 3,012 | 3.09 | 0.43 | 0.09 | 10.1 / 29.7 / 33.0 |
| 80 | 18.9 | 9,928 | 10.49 | 1.22 | 0.36 | 12.3 / 31.3 / 33.7 |
| 80, one crowd | 30.0 | 15,340 | 16.54 | 1.54 | 0.45 | 9.8 / 17.2 / 18.7 |
| 80, 8 speakers | 19.8 | 39,757 | 15.58 | 2.15 | 0.81 | voice 0.30 / 1.27 / 3.07 |

As on 2026-12-22, with no player lost.

### 2026-12-25, kept seats (#267, ADR 0213)

`--seconds 10` (8 with speakers); the node without a hub: 80 players 10.50 MB/s out, 0.33 cores, latency 12.6 / 31.5 / 33.9 ms; with all 80 speaking
17.26 MB/s, 1.60 cores, voice 0.19 / 1.73 / 6.41 ms. As before, with no player lost.

### 2026-12-26, things (#297, ADR 0217)

`--seconds 10`; protocol 5, the node without items: 80 players 10.47 MB/s out, 0.29 cores, latency 12.9 / 31.3 / 33.9 ms; one crowd 16.51 MB/s,
0.49 cores, 9.7 / 17.3 / 18.5 ms. As before, every pose applied.

With `--things` (64 held things, the most an instance has; so many changes per second and holder, each told to all 80), run one after another:

| Things | Changes/s | Told/s to all | Packets/s out | Out MB/s | In MB/s | CPU cores | Latency ms p50 / p95 / p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| no items | | | 9,619 | 10.47 | 1.19 | 0.44 | 12.5 / 31.5 / 33.9 |
| only held | 0 | 0 | 9,831 | 10.48 | 1.20 | 0.34 | 12.8 / 31.3 / 33.9 |
| `--things 0.2` | 12.8 | 1,024 | 10,772 | 10.56 | 1.23 | 0.45 | 12.5 / 31.3 / 33.8 |
| `--things 3.8` | 243 | 19,462 | 29,173 | 12.13 | 1.78 | 1.05 | 12.6 / 31.3 / 34.0 |

Holding costs nothing that shows. CPU without items read 0.29 an hour before, so differences below 0.15 cores say nothing. The last row is
about the most the node's rate allows (4 per second and player): each change went out in a message of its own (#304).

### 2026-12-26, changes of things told together (#304), and worn things (#299)

Protocol 6, `--seconds 10`, run one after another. The node tells what changed 20 times a second at most:

| Things | Changes/s | Told/s to all | Packets/s out | Out MB/s | In MB/s | CPU cores | Latency ms p50 / p95 / p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| no items | | | 9,629 | 10.47 | 1.19 | 0.30 | 12.4 / 31.5 / 33.9 |
| only held | 0 | 0 | 9,703 | 10.47 | 1.20 | 0.31 | 12.9 / 31.4 / 34.0 |
| `--things 0.2` | 12.8 | 1,023 | 10,911 | 10.56 | 1.23 | 0.32 | 12.7 / 31.2 / 33.8 |
| `--things 3.8` | 243 | 19,450 | 11,600 | 11.00 | 1.26 | 0.41 | 12.3 / 31.3 / 33.8 |

The last row costs 0.1 cores more than the one before, where it was 0.6.
