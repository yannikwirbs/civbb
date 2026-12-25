# 0212: The importer makes the textures an emission needs

Status: accepted
Date: 2026-12-25

Adds to ADRs 0202 (memory) and 0203 (emission curves).

## Context

The model's emission is one colour and one texture (#281). lilToon multiplies its emission map by a mask, `_EmissionBlendMask`; we
dropped it without a word, so a surface whose mask lets only a few spots glow glowed everywhere. Unity's Standard shader shows no
emission without its `_EMISSION` keyword, whatever a clip writes (recorded: `tools/unity-truth/Assets/Editor/Emission.cs`), but a curve
here drives every material of its renderer that has the field, and a PBR material always has it.

A mask slot and a switch in the format would be exact in every case, for a format version, shader work and a texture read more on every
toon surface. No avatar in our corpus uses either.

## Decision

1. **lilToon's mask is multiplied into the map** at import, with both alphas (the shader scales the blend by them), in linear light and in
   the size of the larger. Without a map the mask becomes the texture. Both are taken as sRGB, Unity's default. The pair is made once.
2. **Not multiplied, reported:** a mask whose tiling or UV set is not the map's, one that cannot be read, and blend modes other than add.
3. **`_EmissionBlend`** joins the fixed factors of ADR 0203. A curve on it is still dropped with a warning.
4. **Standard without `_EMISSION`** takes no emission curves. Where another material of the renderer does, it gets a black emission
   texture of one texel.

## Consequences

- No format change. Avatars change that have a lilToon emission with a mask or a blend under 1, or clips on `_EmissionColor` and a
  Standard material without the keyword.
- Two images are decoded at once: at most about 200 MiB instead of ADR 0202's 120 (`tests/source_memory.rs`).
- A mask over 4096 by 4096 texels is dropped with a warning, and the whole map glows as before.
- The alpha of an emission map without a mask is still not read.
