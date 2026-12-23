# 0167: Joining players take a free place around the origin

Status: accepted
Date: 2026-12-23

## Context

Everyone started at the world's origin, so people who joined stood inside one another (#218). Worlds carry spawn points
from Phase 2 on; the design doc says nothing about the time before. Player ids grow with every join and wrap at 65,536,
so an id alone names no place near the origin that is sure to be free.

## Decision

1. **The client chooses its own place** (`crates/client/src/spawn.rs`): rings around the origin, 2 m to 11.6 m, places
   1.2 m apart, facing the middle; the innermost ring with a place that is on free ground and 1 m clear of everyone. The
   node knows no world geometry (ADR 0147), and the protocol stays as it is.
2. **It knows the others first.** The client pings right after the join; the node queued the join snapshot before it
   reads that ping, so the pong (`Event::Present`) ends the snapshot. No pose is sent before the place is taken.
3. **Players without a pose yet** (joined at the same time, or still loading their avatar): the search around a ring starts
   by the player's id, and the places that those with lower ids would get now are taken as occupied.
4. **Whatever the player did before the join is dropped**: walking, a seat, the headset's place in its room. It was alone
   then, and two who walked the same way would stand in each other. The view's pitch, the posture and the size stay.
5. **A remote player is shown from its first pose on**, not as a placeholder at the origin before.

## Consequences

- Nobody sees a glide: the first pose is already at the place, and the node counts no teleport.
- A modified client can start anywhere. It could walk or teleport there anyway (ADR 0146).
- The first pose is one round trip later than before.
- Two who join within the same moment can still meet in rare cases, when others stand in the places their ids give.
- In a world without free ground at height 0 around its origin the player stays where it is. World spawn points replace
  `spawn::place` in Phase 2; the rest of this stays.
