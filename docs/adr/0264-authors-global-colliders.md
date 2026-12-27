# 0264: An author's own global colliders

Status: accepted
Date: 2026-12-28

## Context

ADR 0256 left out authors' global PhysBone colliders (`globalCollision` on `VRCPhysBoneCollider`): up to four spheres or
capsules that push every chain that allows collision, on the avatar and on others, without being in its list.

## Decision

- Format, optional, so no version bump: `Dynamics.shared` of `{collider, touch {own, others}}`, an index into
  `colliders` (importer passes remap colliders' nodes but never reorder them). At most four, spheres and capsules that
  push outwards, none on an item. `touch` says whose chains it may push; the chain's `touch` must allow it too.
- Own chains: added to the chain's colliders, once if the chain names it, never if the chain carries it (as for hands).
- Others' chains: visitors beside the hands or palms, under ADR 0256's permission and bounds.
- Exporter: `True` is own and others; `Other` is the two bools if `globalCollisionFlags` has bit 0; a further or unfit
  one stays a normal collider and is reported.

## Consequences

- Assumed, not verified: bit 0 of the flags is avatars and bit 1 worlds (-1 everything), and a chain never meets a
  collider that moves with it.
- Packages built before have none until exported again. This closes that point of ADR 0256; grabbing (#261) stays.
