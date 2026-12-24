# 0202: MToon's light settings are reported as losses; a texture read at import may take 64 MiB

Status: accepted
Date: 2026-12-24

Adds to ADR 0196 (losses, aligned curves) and supersedes the last clause of ADR 0099 point 3 (V scale and V offset keyed at
different times).

## Context

ADR 0196 left MToon properties that were dropped without a word, one approximated curve pair, and textures that the importer
decodes up to 16384 texels a side: a PNG of 300 kB could take over 1 GiB (#271). Checked in UniVRM v0.131.5 (`MToonCore.cginc`,
`vrmc_materials_mtoon_lighting_mtoon.hlsl`) and in the specification of `VRMC_materials_mtoon`.

## Decision

1. **Reported, not added** (no field in the Toon model): the rim's lift and light mix, the outline's light mix, 0.x's light colour
   attenuation, ambient light by direction, and 1.0's rim and shading shift textures. As in ADR 0196 a warning names the material
   and the property and comes only where the loss shows: no rim warning for a black rim, no outline warning for a black or
   undrawn one. 1.0 counts its matcap as part of the rim.
2. **Defaults:** 1.0's rim and outline take the light unless told otherwise, so most of its rims and matcaps are reported: ours
   stay bright in the dark. The default tenth of ambient light by direction (0.x 0.1, 1.0 equalisation 0.9) is not reported:
   every material has it.
3. **V scale and V offset** get each other's keys (`aligned`), and their sum is exact, a step beside a moving curve included.
4. **Memory:** an image whose texels the importer reads (outline widths, Unity ramps and gradients) may take 64 MiB as stored and
   as RGBA8, 4096 by 4096 texels, checked from its header. Larger ones are reported and not read. The texture itself is kept.
   Not a stream of rows: that needs the `png` crate directly and does nothing for JPEG.

## Consequences

- No format change. At most about 120 MiB while such a texture is read (baseline JPEG and PNG, `tests/source_memory.rs`).
- An outline width texture over 4096 by 4096 that differs in R and G shows its G channel, with a warning.
- The compiler's own decoding (`texture::decode`, 16384 a side) is unchanged; its encoder needs far more anyway.
