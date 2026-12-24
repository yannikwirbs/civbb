# 0192: PhysBone chains move where they are drawn, below mirrored and uneven scales too

Status: accepted
Date: 2026-12-24

## Context

Since ADR 0189 a node's scale is drawn on every axis, but the chain solver still placed nodes with `Pose`, which holds the X scale
only. Below scale (-1, 1, 1) it saw the part turned half round instead of mirrored: a chain turned over at rest, and with gravity
one that is drawn hanging down was swung up (#254). Below a scale of 0 with `immobile` a chain became NaN, and without `pull`
it stayed collapsed or folded after the scale came back.

The SDK's own behaviour here is not recorded and must not be (ADR 0155), so the rules below are geometry.

## Decision

1. For nodes at or below a mirrored or uneven scale the solver keeps, beside the `Pose`, the 3x3 matrix that the pose's rotation
   leaves out (`civbb_dynamics::world`, `Shape`). Positions, endpoints, colliders, limit frames, `immobile` and held poses go
   through it, and the turn a bone needs is found in its parent's space. A mirrored part moves as the exact mirror image,
   its limits and colliders mirrored with it.
2. Radii and capsule heights scale with the absolute X scale of their node, as contacts do.
3. Every other node takes the old path and gives the same bits, also on an avatar that has such nodes elsewhere.
4. A bone whose rest length was under 1 µm in the last step and no longer is starts again at rest, still. `immobile` carries nothing
   out of a frame scaled flat, and a chain in one takes no pose.
5. Below an uneven scale the solver holds the bone's length in the world and writes only its direction, except where a grab
   stretches it: the drawn length changes as the bone turns, as with any rotation in Unity.
6. A contact that was off, or is new, has no speed in its first pass, and a pair with such a contact has speed 0 for `OnEnter`'s
   `min_velocity`. Comparing it with the other's own speed would make every prop switched on while walking enter at walking speed.

Not chosen: running the solver on matrices throughout. It costs every avatar, changes the bits of the recorded cases, and blending
matrices between steps shrinks them.

Supersedes, for chains, point 2 of ADR 0189.

## Consequences

- Avatars with uneven scales above or in a chain sway differently from before (Megumi's hair bone has 1.10, 0.71, 1.10).
- Approximate: below an uneven scale, collisions deeper in a chain see joints where the solver's lengths put them, not where
  the drawn lengths do; a radius knows one axis.
- Avatars without such scales pay for the check: about 1 µs of 35 per step with 148 nodes and 81 particles.
- IK, constraints and the offsets, rotations and sizes of contacts keep `Pose`: a contact set off from a node below a mirrored
  scale still sits on the wrong side of it.
