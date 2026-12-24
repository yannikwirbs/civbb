# 0203: The importer multiplies emission curves by the factors it stores with the colour

Status: accepted
Date: 2026-12-24

Supersedes the second consequence of ADR 0173 (curve values replace the stored colour without the importer's factors).

## Context

The model has one emission colour. The importer stores Unity's colour times the shader's factors in it: Poiyomi's
`_EmissionStrength`, lilToon's alpha (its blend) and gradient. A curve on the colour replaced the product, so a Poiyomi emission of
strength 3 played at a third (#239). Curves on `_EmissionStrength` and on lilToon's `_EmissionColor.a` were dropped with a warning.

A factor of its own in the format would be exact, also where a renderer's materials have different strengths. It needs a format
version, a migration and a second animated field, for what the importer can compute except in that case.

## Decision

1. **Curves on the colour** are multiplied at import. Where the factor never changes they stay sRGB-encoded, as Unity blends them:
   `to_srgb(factor * to_linear(v))` at each key, with the tangents scaled by the change between the keys. A factor of 1 leaves
   them as they are.
2. **Curves on the strength or the alpha** are multiplied into the colour's, per clip. Then the renderer's emission curves are
   linear, with three keys more between two where the colour moves. A clip without one of the two takes the material's value.
3. **The strength alone** does not bind the colour, which stays as saved (ADR 0062): its curves are the strength times that, exact.
4. **lilToon's alpha is part of the colour:** where clips animate only red, green and blue Unity writes it as 0 (ADR 0067), and
   nothing glows.
5. **One factor per renderer:** its first material's that has any. If others differ, that is reported; a strength curve over
   materials of different colours is dropped with a warning, as it would paint them alike.

## Consequences

- No format change; converted packages change only for avatars that animate such an emission.
- Colour and strength moving in different clips that play at once combine with each other's defaults, as V scale and offset do
  (ADR 0099). A cross-fade between clips of different strengths blends linear colours, where Unity blends colour and strength.
- Toon Standard's emission curves are still dropped with a warning: its names are not mapped.
