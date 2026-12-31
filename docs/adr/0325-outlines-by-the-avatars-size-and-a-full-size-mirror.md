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

2. The mirror's image has the view's size, `mirror::SCALE` 1.0 (replaces point 7 of ADR 0174; deviates from design doc §6,
   "reduced resolution"; the rest of 0174 holds). A fixed half hits a small window harder than a headset, and at 1.0 the
   surface samples pixel centres: at 0.5, 46 % of the covered pixels of a test picture differ from the direct view, at 1.0
   under 2 %.

   Cost on the reference PC, 12 local avatars 3 times each at 4128 x 2208, offscreen, release, median of seven alternating
   runs in ms (range), while other builds ran:

   | mirror | GPU | CPU |
   |---|---|---|
   | off | 1.48 (1.22-1.66) | 0.56 |
   | on, 0.5 | 1.72 (1.67-2.04) | 0.64 |
   | on, 0.75 | 2.28 (1.66-3.34) | 0.67 |
   | on, 1.0 | 2.74 (1.82-3.96) | 0.66 |
   | near, 0.5 | 0.98 (0.93-1.16) | 0.56 |
   | near, 0.75 | 1.27 (1.15-1.49) | 0.58 |
   | near, 1.0 | 1.87 (1.40-2.11) | 0.60 |

   A second series at 1.0 (four to five runs): off 1.68, on 2.33, near 1.85. Single runs jump by 2 ms (clock states, #206).
   The limits were 1.5 ms more than off for `on` and 2.5 ms in all for `near`.

   Memory at 4128 x 2208 and 4x MSAA: the image 36 MB, the mirror pass's multisampled colour and depth 146 MB each, 328 MB
   in all, against 82 MB at 0.5. The graph's pool gives each attachment of a frame its own image, so none is shared with the
   main pass.

## Consequences

- An avatar at its own size is drawn exactly as before.
- A mirror costs up to a second full view in pixels. The governor (design doc §8, Quest) has `SCALE` to lower.
- Not seen in a headset yet (#206, part 3).
