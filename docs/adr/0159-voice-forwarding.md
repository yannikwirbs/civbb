# 0159: Voice through the node: the nearest twelve speakers, forwarded at once

Status: accepted
Date: 2026-12-22

## Context

Design doc §13: voice is Opus in QUIC datagrams, and the node "forwards each listener the nearest and loudest speakers up
to a cap" without decoding. It leaves open the cap, how loudness is known, and how voice and poses share a connection.

## Decision

1. **A voice datagram** holds one 20 ms Opus frame of 1 to 160 bytes (twice 32 kbit/s), the speaker's frame count and the
   server time of its first sample. Added to version 1 in place, as ADR 0148 point 7 allows before a release.
2. **Whom a listener hears:** the 12 nearest players talking within 25 m. Someone heard already counts as 15 % nearer, so
   two at the edge do not take turns. A player talks until 300 ms after its last frame. Chosen again when someone starts
   to talk and every 100 ms while anyone does. Who has sent no pose is nowhere and is not heard.
3. **No loudness.** The node cannot measure it, so a level would be the speaker's own claim, and claiming to be loud would
   be the way to get heard. Silent players send nothing, which already leaves the talking ones. This deviates from the
   design doc's "and loudest".
4. **Forwarded when it arrives**, not on the 60 Hz tick (ADR 0156), which would add up to 17 ms.
5. **Poses give way:** poses leave 16 KiB of a connection's 64 KiB datagram queue free, so voice always finds room and a
   slow receiver loses poses first. Each tick starts with another sender, so the loss is spread over all.
6. **A speaker who is heard moves at the full rate** (`interest::Rate::at`).
7. **Validation** (ADR 0146): 55 frames a second and 25 at once per player, else `Rate`; a time over 1 s off is `Range`; an
   empty or longer frame is `Malformed`.

## Consequences

- Measured with 80 players (`docs/load-test.md`): each stream to a listener costs about 7 to 9 kB/s, as most frames
  travel in a packet of their own. 8 people talking add 5 MB/s and 0.7 cores, everyone talking 7 MB/s and 1.1 cores.
  Voice takes 0.2 to 0.4 ms (median) through the node.
- Over a 30 kB/s line with 20 people moving, 92 % of the voice frames arrive, 79 % without point 5's reserve.
- If packets get too expensive, frames could wait up to 5 ms for each other.
- Worlds that change voice distances or put a speaker on a stage (§13) need the range and the choice per world: Phase 2.
- Mute and block (#225) can stop a stream at the node by leaving a speaker out of the choice.
