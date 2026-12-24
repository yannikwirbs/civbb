# 0200: Contacts are where they are drawn, below mirrored and uneven scales too

Status: accepted
Date: 2026-12-24

Changes the last consequence of ADR 0192 and, for contacts, point 2 of ADR 0189.

## Context

A contact was placed with its node's `Pose`, which holds the X scale only. Below scale (-1, 1, 1) an offset of (0, 0.1, 0) landed
at -Y, and a turned capsule or box pointed the wrong way (#268). A box below (-1, -1, -1) was right but for its +Z face, which
*Use Face Proximity* measures from.

As for chains, the SDK's behaviour here is not recorded and must not be (ADR 0155): the rules are geometry.

## Decision

1. `Participant::drawn` gives the contact pass the avatar's local transforms and world matrices. The client has the matrices already,
   for avatars that need them; for all others it is `None`.
2. A contact whose node is at or below a mirrored or uneven scale takes its centre from the node's matrix. Its capsule axis points
   where that axis is drawn. Its box has the drawn +Z, and the +Y closest to the drawn one at a right angle to it: a shear does not
   skew a box. A mirrored part's contacts are its mirror image.
3. Sizes stay as they were: scaled by the absolute X scale of the node (ADR 0179).
4. Every other contact takes the old path and gives the same bits, also on an avatar that has such nodes elsewhere.

Not chosen: the solver's `Shape` per node (ADR 0192). The matrices exist already; shapes would be computed again after the chains.

## Consequences

- An avatar without such scales pays one check per contact. One with them walks from each contact's node to the root.
- A size below an uneven scale knows one axis, so a contact can be larger or smaller than the part it sits on is drawn.
- IK and constraints still keep `Pose` (ADR 0189).
