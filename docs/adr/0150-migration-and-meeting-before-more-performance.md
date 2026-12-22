# 0150: Migration and meeting people come before more performance

Status: accepted
Date: 2026-12-22

## Context

The December review (`docs/ai/reviews/2026-12-review.md`) measured Phase 1's gate scene early: 39 converted avatars
take 0.56 ms of CPU and 0.98 ms of GPU at the pixel count of both Quest 3 eyes, about a tenth of the 11.1 ms budget
(a kinder scene than an instance, #209). Meanwhile the two risks design doc §22 rates highest were not being worked:

- *Migration* is proven on clean base models only. No local avatar uses Modular Avatar, NDMF or VRCFury, has
  particles, lights or cloth, and the exporter dropped such components without a word. #97 sat in Phase 3.
- *People meeting*: no two clients had left loopback, and names, blocking, mirrors, reconnecting and package trust
  had no issue.

## Decision

1. #97 (Modular Avatar, NDMF, VRCFury) moves from Phase 3 to M1.8, with worn avatars for the corpus (#207).
2. LOD switching (#63) moves to Phase 3 and clustered lights and shadows (#62) to Phase 2, where Quest and converted
   worlds need them. No performance work in Phase 1 without a number from the gate scene (#209) that asks for it.
3. A two-person playtest over the internet (#202) happens as soon as public-key verification (#201) allows, before
   the hub and voice are finished.
4. In M1.5 the load generator (#190) comes before interest management (#188), and the relay moves to a tick per
   instance that packs due poses per receiver (#188's comment).
5. No instance is open to strangers before blocking, names (#204) and the review and legal gate (#211).

## Consequences

- The governor's ladder (design doc §8) waits; the update-rate and impostor steps have no issue until Quest needs them.
- If #209's honest scene misses the budget, point 2 is reversed.
