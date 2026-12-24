# 0196: MToon 0.x imports as its shader shows it, not as UniVRM migrates it; what has no place is reported

Status: accepted
Date: 2026-12-24

Adds to ADR 0186 (tangents) and 0173 (`[HDR]` colours a curve binds).

## Context

Six things of MToon 0.x were wrong or dropped without a word (#266). Checked in UniVRM v0.131.5 (MIT; `MToon.shader`,
`MToonCore.cginc`, `VRMMToonTextureImporter.cs`, `MigrationMToonMaterial.cs`) and in the tags of Santarh/MToon:

- `_RimColor` is `[HDR]` in every version that has it (from 2.0 on), so files hold it linear. The migration to 1.0 converts it
  from sRGB nevertheless.
- The outline width is the texture's R channel, and UniVRM loads that texture as sRGB. 1.0 and our renderer read G, linear.
- UV animation, the rim texture and the shading grade texture have no field in our Toon model. `_MainTex_ST` moves every
  texture but the matcap; our curve field moves the base texture.

## Decision

1. Where the migration and the 0.x shader differ, the shader wins: it is what the creator saw. The rim colour is taken as saved,
   and an animated one gets the converted default of ADR 0173.
2. **Outline width:** if a drawn outline's texture differs in R and G, the importer adds a grey copy of R for the outline. The other
   uses keep the original. Not a channel field: that needs a format version for a rare case. The texture is sRGB in VRM 0.x
   files; in Unity exports it stays linear, as before.
3. **Reported, not added:** UV animation (needs time in the shader, #94), the rim texture, the shading grade texture and a
   `_MainTex_ST` curve on a material with more textures. Each warning names the material and the property, and comes only where the
   loss shows.
4. **Shift and toony keyed at different times:** both curves get the keys of either (a cut cubic stays the same cubic), then each key
   is converted. Exact where one of them rests; where both move, one cubic with the right values and slopes at its ends. A step
   beside a moving curve becomes a flat stretch with the step in its last instant.
5. **Tangents** are also made for the first normal map that a material-slot animation brings to a submesh whose own material has none.

## Consequences

- No format change. Rims of 0.x materials get brighter: saved 0.5 showed as 0.21.
- The importer decodes the width textures of 0.x outlines, each image once and within the limits of every other decode.
- Two normal maps on different UV sets, one drawn and one swapped in, share the first one's tangents.
