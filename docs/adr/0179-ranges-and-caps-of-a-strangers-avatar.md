# 0179: Ranges for an avatar's numbers and caps for its lists

Status: accepted
Date: 2026-12-24

## Context

The full review of 2026-12-23 (findings U4 to U8 and U10, #245) showed avatars that pass validation and then panic every client
that shows them, or stall it for seconds per frame. Validation asked only for finite numbers, but finite numbers overflow once
squared, and several lists had no cap. One case needs no malice: a box contact on a mirrored node.

The numbers below come from the local corpus: 64 files (the 13 Unity exports, raw and compiled, the older GLB exports, four VRM
files and Khronos' samples).

## Decision

**1. Ranges, checked by `validate`.** Beyond them a document is refused, not clamped, so that what is drawn is what was made.

| Numbers | Limit | Corpus maximum |
| --- | --- | --- |
| offsets and sizes of nodes, colliders, contacts, chain endpoints | 100,000 | 90.6 |
| scale of a node, either sign, 0 allowed | 10,000 | 100 |
| settings of chains (curves too) and constraints | 1,000,000 | 180 |
| rotations: squared length off 1 by | 0.001 | 0.000009 |

They are far below the square root of f32's largest number. Unity stores collider and contact rotations as they were typed, and
the exporter does not normalise them. So the importer does: only rotations outside the tolerance, so that good ones keep their
bits. A zero rotation becomes none, as in Unity.

**2. Caps on lists,** each summed over the avatar unless it says otherwise:

| List | Cap | Corpus maximum |
| --- | --- | --- |
| nodes ignored by chains | 4,096 | 5 |
| colliders named by chains, none twice in one chain | 4,096 | 170 |
| constraint sources | 16,384 | 23 |
| transition conditions | 262,144 | 896 |
| state actions with their operations and parts | 65,536 | about 130 |
| mask nodes and body parts | 65,536 | 0 nodes, 2 parts in a layer |
| children of blend trees | 16,384 | 55 |
| children of one freeform tree (its cost is quadratic) | 256 | 18 |
| curves of the clips that states play, counted per use | 2,000,000 | 6,831 |
| skin joints | 65,536 | 6,340 |
| submeshes | 4,096 | 84 |
| blendshapes bound by the face | 4,096 | 16 |
| animator groups | 512 | 5 |
| humanoid bones, muscle frames | 55 each (all there are) | 55 |

Submeshes of a mesh or of one of its levels may together not name more indices than the level has (equal in the whole corpus):
ranges that overlap would draw the same triangles again and again.

**3. The systems hold by themselves too.** Clips move bones to any number a curve reaches, so validation alone cannot rule out an
overflow. A contact normalises its rotation and takes its node's scale without the sign, and one that is nowhere (not a number)
touches nothing. A graded value that is no number counts as 0. IK and the grab bound lengths without `clamp`, which panics on a
range that is no number.

**4. Two costs no list shows** are bounded where they arise:

- Chains may overlap, so 1,024 of them could simulate each node over again. All chains of an avatar together get 16,384
  particles (corpus maximum 255). Later chains keep only their root, which does not move.
- A contact that reaches over more than 27 cells of the grid is compared with every other one instead of being entered in each
  cell. The result is the same.

**5. A fuzz target runs what validation lets through:** `avatar_run` changes numbers and lists of an avatar with some of
everything and steps it. A second of the same is in the gate (`crates/client/tests/hostile.rs`).

Slowest frame of the worst avatars found within the caps, one avatar, release build on the reference PC:

| Avatar | Slowest frame |
| --- | --- |
| 512 senders and 512 receivers, boxes of 6 m | 74 ms (2,420 ms without point 4) |
| 1,024 chains over the same 255 bones | 10 ms (184 ms without point 4) |
| 8 chains of 255 bones with 512 colliders each | 17 to 22 ms |
| 64 freeform trees of 256 children | 17 to 22 ms |
| 16,384 plays of a clip of 87 curves (1,400,000) | 11 to 17 ms |

## Consequences

- No client ends or stands still for seconds because of one avatar's numbers or lists. An avatar at the caps still costs several
  frames' time, and several of them add up. Holding an avatar to a time budget is a matter of the cost profile, not of these caps.
- An avatar beyond a cap is refused with the cap's name. The caps are 10 to 800 times what the corpus needs, but it
  holds no avatar with hundreds of toggles: raise a cap when a real avatar meets it, and measure its worst case again.
- `Caps` stay fields, so that a platform tier may lower them. The ranges are constants: they are about arithmetic, not cost.
- Material values are still not checked at all. They reach shaders only, where they spoil that avatar's own pixels.
