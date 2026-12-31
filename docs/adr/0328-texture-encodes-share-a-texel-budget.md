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

- The peak is that of one 4096 texture. Extrapolated from the figures above: about 5 to 6 GB for avatar textures, under 9 GB for noise. No runtime
  texture is larger, so it holds for every source. A 4096 encode and whole builds were not measured: the PC never had the 20 GB free that the
  guard for such runs asks for.
- Time of one 2048x2048 encode, one thread against all 16: UASTC 13.2 to 4.5 s, XUASTC 90 24.5 to 8.5 s, XUASTC 75 22.4 to 6.6 s. Memory is the
  same. An avatar with several 4096 textures now encodes them one after another, about 3x faster each, instead of four side by side: its
  `compress` time may grow by about a third (not measured).
- Packages are byte for byte the same; the texture cache is emptied once, because its key has the text of `texture.rs` (ADR 0097).
- Going below needs an encoder that keeps fewer candidates, which changes the bytes.
