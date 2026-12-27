# 0241: The importer makes the shade's curves for animated colours

Status: accepted
Date: 2026-12-27

## Context

A toon material's `shade_color` is for most Unity families `_Color` times something. A clip on `_Color` drove `BaseColor`
alone (#321), and one on lilToon's `_ShadowColor` wrote `ShadeColor` without `_Color`. A factor in the format would be a
format version for one case (as in ADR 0203).

## Decision

The importer keeps, per material, the factor between shade and lit colour (lilToon: `_ShadowColor`, or 1 without
`_UseShadow`; Poiyomi: 1 or 0.75; Toon Standard: `_ShadowAlbedo`; TSF: 1; unknown: 0.75) and writes the `ShadeColor`
curves itself. A curve drives every material of its renderer, so all its toon materials, also those swapped in, must have
a factor; they get the first one's, reported where they differ. MToon, UTS2, Mobile Toon and Matcap, Standard and Unlit
have none, nor has lilToon with a shadow texture: they keep their shade. With lilToon's shadows off on every material,
`_ShadowColor` curves are dropped, as the shader does not read it.

Curves stay sRGB-encoded where one of the two colours is animated, and are linear with extra keys where both are.

## Consequences

No format change. Packages of avatars that animate `_Color` change. A colour and a shadow colour animated by different
clips that play at once each combine with the other's saved value, as in ADR 0203. A shadow texture mixed from the lit
colour stays as saved and is reported. This narrows ADR 0232's "Clips on `_Color` do not reach it" to shadows with a mixed
texture.
