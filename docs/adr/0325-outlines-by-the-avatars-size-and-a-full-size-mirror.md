# 0325: Outlines by the avatar's size, and a full-size mirror

Status: accepted
Date: 2026-12-31

## Context

Both found in the owner's checks of 2026-12-30: an avatar made small had thick outlines (#379), and the mirror's image was
blocky (#375).

## Decision

1. Outline width (replaces "Width" of ADR 0034). The width is in metres of the avatar as built, so a resized avatar has
   outlines times its size. The size (`Island::origin.scale`) goes into the draw record (`Draw::scale`, a fifth word), not into
   the material, which all copies of a package share, and not into the skinned vertex, where a scaled bone or a root scaled in
   Unity would change today's pictures. All sources alike (lilToon, Poiyomi, MToon 0.x and 1.0's world mode, whose "world
   coordinates" would keep metres at any size): a resized avatar has to look like itself. Worn things follow their own
   instance's size. An avatar whose root is scaled in Unity (#256) keeps what it got, the source's width in metres, as its
   export is "as built". Not built: width by distance (`_OutlineFixWidth`), screen-space outlines, per-bone scale.

   lilToon multiplies the width by the skinned object-space normal without normalising it (`lil_common_functions.hlsl`,
   `lilCalcOutlinePosition`); whether Unity leaves the scale of root and bones in that normal is not checked. If an export with
   a scaled root ever differs from Unity in its outline, begin there.

## Consequences

- An avatar at its own size is drawn exactly as before.
