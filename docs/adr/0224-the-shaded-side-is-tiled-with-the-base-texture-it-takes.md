# 0224: The shaded side is tiled with the base texture it takes

Status: accepted
Date: 2026-12-26

Supersedes the last sentence of ADR 0025's point 2 (`_MainTex_ST` moves the base colour texture only).

## Context

A clip on `_MainTex_ST` moved the lit side of a toon material and left the shaded side where it was (#293). What the shaders do
(lilToon and UTS2 read again for this, the others as ADRs 0050 and 0196 and the importer's notes have them):

- lilToon, Poiyomi, the VRChat Mobile shaders and TSF shade the main texture's own sample. lilToon's `_ShadowColorTex` and MToon 0.x's
  `_ShadeTexture` have no tiling of their own: both are sampled at the main texture's coordinates.
- UTS2 samples `_1st_ShadeMap` with `_1st_ShadeMap_ST`, unless `_Use_BaseAs1st` takes the main texture's sample. Both UTS2
  materials of our corpus have one image in both, so equal slots do not say that the shaded side follows.

A curve drives every material of its renderer, so whether the shaded side follows belongs to the material, not to the curve.

## Decision

1. **`BaseColorTransform` also places the shade texture where that is the base texture on the same UV set** (`Toon::shade_follows_base`).
   Told by the texture's index, not by equal tilings: a scrolling texture can pass the shade's tiling, and would hold on to it.
2. **A shaded side with a tiling of its own gets another index.** Where a clip moves the base texture, the importer adds a second entry
   of the same image for UTS2's own shade map, and for native materials whose two tilings differ.

## Consequences

- No format change; packages built before play by the new rule once loaded. A UTS2 avatar built before with one image in both slots
  and an animated main tiling would move its shaded side until it is built again.
- The second entry costs the texture's memory a second time, only on materials with such a clip.
- A shade texture of another image stays behind on MToon and lilToon, as do their normal maps and masks. `moved_alone` reports it.
- A native material cannot say that two equal tilings move apart, except with two images.
