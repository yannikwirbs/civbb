# 0272: The clamped light colours rims, matcaps and outlines, and clips switch an emission on

Status: accepted
Date: 2026-12-28

Extends ADRs 0054 (lilToon's light limits), 0099 (native material curves) and 0203 (emission curves).

## Context

Cokoro's brightness dial and emission toggle were red against Unity (#110). Two things were missing:

- lilToon multiplies its rim, matcap and outline by the light it clamps (`_RimEnableLighting`, `_MatCapEnableLighting`,
  `_OutlineEnableLighting`, all 1 unless changed). Ours added them unlit, which shows as soon as the light is not 1: an avatar
  dimmed by `_LightMaxLimit` kept a bright visor, helmet and outline.
- Curves on `_UseEmission`, lilToon's switch, were dropped. A material saved with it off lost its emission at import, so
  that no curve could have turned it on.

## Decision

1. `LightClamp::accents { rim, matcap, outline }`, each 0 (as it is) to 1 (times the clamped light). The matcap's applies to those
   that add or multiply; one that replaces is lit already. Only lilToon sets them; Lite's rim is always lit, its matcap never.
2. `Emission::strength` multiplies the colour, and `MaterialField::EmissionStrength` animates it. `_UseEmission` drives it.
3. A lilToon material with its emission off gets one of strength 0 only if a clip switches it on a renderer that has the material;
   otherwise its textures would stay in the package for nothing.
4. Toon Standard's `_EmissionStrength` is a factor on the stored colour, as Poiyomi's (ADR 0203).
5. lilToon's second matcap (`_UseMatCap2nd`) is imported too: the format and the renderer had room for it since Poiyomi's.
   Both take the first one's lighting switch.
6. `FORMAT_VERSION` stays: both are left out where they have their defaults, as for ADRs 0256 and 0264.

## Consequences

- Avatars have to be built again to change. A build from before this ADR refuses a package that uses the new fields.
- A material that only a slot curve brings in, saved with its emission off, still has none to switch on.
- MToon's `_RimLightingMix` and `_OutlineLightingMix` stay unmodelled: without a clamp there are no accents.
