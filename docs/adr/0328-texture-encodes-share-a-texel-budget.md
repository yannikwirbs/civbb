# 0328: Texture encodes share a budget of texels, and a large one has all threads

Status: accepted
Date: 2026-12-31

## Context

`civbb build` encoded up to four textures at once, whatever their size (ADR 0029). An XUASTC encode keeps up to 16 candidates of every 4x4 block until
the level is done. Taro, with five 4096x4096 textures, peaked at 17.2 GB (#395).

Bytes per texel of one XUASTC 75 encode (peak private memory of a test process): 280 to 365 for the 4096 textures of FALL_COKORO and Taro
halved to 2048, 383 for generated noise at 2048 (520 counted from the start of the process, 510 for noise at 1024 in its own process).

## Decision

1. The textures being encoded have at most 4096 x 4096 texels together: one of 4096, or four of 2048. Still at most four at once, the largest first.
2. A texture that takes more than half of that is encoded on all of the PC's threads by Basis Universal itself. Without RDO (quality 100 UASTC, and
   XUASTC) its threads work on separate blocks, and the bytes are the same as on one thread (tested for every codec of the ladder).
3. The budget is fixed, not taken from the PC's free memory: a build behaves the same everywhere.

## Consequences

- The peak of the encode is that of one 4096 texture: about 4 to 7 GB for avatar textures, under 9 GB for noise. It bounds the encode of every
  source, not what comes before it: decoding and resizing an image above the cap, and the atlas's sources, are outside the budget (#400).
- Whole builds (release, this commit's encoder settings, one at a time; peak private memory, `compress` seconds, the old build in brackets). The old
  runs were beside other builds on throttled cores, so the times don't compare exactly.

  | avatar | peak | compress | package |
  |---|---|---|---|
  | Tessakuchan | 0.73 GiB (0.8 GB) | 5.8 s (8.1 s) | same bytes |
  | Inuinu | 4.32 GiB | 17.6 s (41.7 s) | same bytes |
  | Taro | at least 6.17 GiB, stopped after 130 s (17.2 GB) | not finished (324 s) | not compared |
  | Ostgaroa | at least 4.11 GiB, stopped after 25 s | not finished (101 s) | not compared |

  Taro and Ostgaroa were stopped by the memory guard because other programs held the rest of the PC's memory. Finished numbers: TODO (#395).
- Taro's 6.17 GiB is one encode: by the budget no second texture is encoded or decoded beside a 4096 (a waiting worker has not decoded yet), and of
  earlier textures only the KTX2 bytes remain. There is nothing to release earlier.
- Time of one 2048x2048 encode, one thread against all 16: UASTC 13.2 to 4.5 s, XUASTC 90 24.5 to 8.5 s, XUASTC 75 22.4 to 6.6 s. Memory is the
  same. An avatar with several 4096 textures encodes them one after another, about 3x faster each, instead of four side by side.
- Packages are byte for byte the same; the texture cache is emptied once, because its key has the text of `texture.rs` (ADR 0097).
- Going below needs an encoder that keeps fewer candidates, which changes the bytes.
