# 0256: Hands push PhysBones

Status: accepted
Date: 2026-12-27

## Context

VRChat's PhysBones with "Allow Collision" meet global colliders: every player's hand and finger colliders, the avatar's
own included (#108: a skirt rests on its owner's hands). Its filter is own / others. Listed colliders count whatever
the setting is (#92).

## Decision

- Format, all optional, so no version bump: `Chain.touch {own, others}` and `Dynamics.global` (spheres and capsules
  that push outwards, at most 16, none on an item: "Who touches me" is about players). The exporter writes them from `allowCollision`/`collisionFilter` and the
  descriptor's hand and finger colliders, and always reads a PhysBone's `colliders` list.
- Own hands join the chain's colliders, except those at or above the chain's root or on a bone it drives: such a hand
  moves with the chain and would push it for ever. This is our choice; what the SDK does there is not known.
- Others' hands: each client simulates every chain itself, so nothing is sent. After the contact pass each island's
  hands go to the other islands whose chains take them, for their next step (one frame late, as contact values are),
  if `permits(receiver, sender)` allows it, so "Who touches me" rules this too. A hand sweeps from where it was; one
  that moved over 1 m was put there.
- An avatar without `global` but with humanoid hands (VRM, older packages) offers one capsule along each palm.
- Against hostile avatars, others' hands: finite, radius at most 0.5 m, length at most 1 m, at most the 40 nearest per
  receiver, in an order that does not depend on the islands' (ADR 0104).

## Consequences

- Avatars without `touch` step bit for bit as before. Packages built before have none until exported again.
- Not verified against the SDK: no recording has hands on chains (ADR 0155).
- Authors' own global colliders (`globalCollision`) and grabbing (#261) are not built.
