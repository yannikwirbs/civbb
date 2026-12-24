# 0182: Who falls off the world comes back to a free place

Status: accepted
Date: 2026-12-24

## Context

Nothing stopped a fall: whoever walked off the test world's edge fell for ever, faster than the node takes poses after 5 s
(#248). The design doc says nothing about it, and worlds carry neither spawn points nor a height to come back at before
Phase 2. ADR 0146 allows teleports "for respawns", which the client did not have.

## Decision

1. **20 m below the world's lowest point** (its lowest triangle, or the origin if that is lower) the player is put at a free
   place, `spawn::place` as on joining (ADR 0167), standing still; offline as well, as player 0. A world without a free
   place gives the origin. Flying does not change it, so a flyer below the world comes back too.
2. **Why 20 m.** Falling that far takes 2.02 s, and the node gives a teleport back every 2 s (ADR 0146), so somebody who
   falls again and again never runs out of them. The way back is at least 20 m, which the node takes for a teleport (no
   climb, ADR 0147) and the others' buffers step over (ADR 0148) unless poses are missing for a third of a second.
3. **The client decides**, as it does about its place on joining: the node knows no world geometry.

## Consequences

- The others see the player fall and then stand somewhere else, never on the way. `tests/spawn.rs` checks it, and that the
  node drops no pose, for two falls in a row.
- A fall of more than about 130 m inside a world passes 50 m/s, where the node drops poses until the player lands. No world
  has that yet; Phase 2 worlds can bring their own height, spawn points and teleport limits.
