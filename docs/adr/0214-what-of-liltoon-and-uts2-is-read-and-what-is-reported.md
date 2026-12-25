# 0214: What of lilToon and UTS2 is read and what is reported

Status: accepted
Date: 2026-12-25

Adds to ADR 0212, whose last consequence no longer holds.

## Context

The shaders' sources show more than we read (#288): the alpha of lilToon's emission map scales its blend also without a mask, lilToon has
a second emission, lilToon Lite reads fewer properties than the full shader, and UTS2 can push its outline by position. No avatar in our
corpus uses any of it, and the model has one emission, a texture without alpha, and outlines along the normals.

## Decision

1. **The map's alpha is multiplied into it** without a mask too, by the code of ADR 0212. A map without alpha stays the texture it is.
2. **The second emission is reported**, not mapped, also where the first is off: its curves name other properties, and they would not
   drive it.
3. **lilToon Lite's emission is the colour times the map**, without alphas, blend, gradient or main strength, which a material keeps from
   the full shader it used before. Its own mask (`_TriMask`) is reported.
4. **UTS2's outline by position is twice as wide**, as its shader has it, and drawn along the normals, which is reported. The two agree on a
   convex mesh around its origin, which is what that mode is for.

## Consequences

- No format change. Avatars change that have a lilToon emission map with alpha, use lilToon Lite, or UTS2 with `_OUTLINE_POS`.
- Every emission map of lilToon is decoded once at import. Unity can drop an image's alpha by an import setting, which the file does not
  show; such a map gets darker here than there.
- Lite's matcap, shadow and rim are still mapped as the full shader's.
