# 0227: lilToon Lite is read as the full shader set to look like it; other shade images stay behind a moving tiling

Status: accepted
Date: 2026-12-26

Adds to ADR 0214, whose last consequence no longer holds.

## Context

lilToon Lite has fewer properties than the full shader, and a material switched to it keeps the full shader's in its file. We mapped
those as if Lite read them (#294, read from lilToon 2.4.1's `LIL_LITE` branches). No avatar of our corpus is known to show it.

Lite's matcap adds or multiplies (`_MatCapMul`) without tint, strength or mask of its own. Its first shadow is the lit colour turned
towards `_ShadowColorTex` by that texture's alpha, its second a texture alone, neither with a colour or strength. It has no normal map,
rim shade or tone correction, and its rim ignores the colour's alpha.

lilToon samples the emission's mask on the first UV set where the code that scrolls it is compiled in (in the Editor, and in the multi
shader), else over the main texture's tiling too. An upload compiles it out where no material scrolls a mask.

MToon's `_ShadeTexture` and lilToon's `_ShadowColorTex` are sampled at the main texture's coordinates. ADR 0224 moves them with an
animated `_MainTex_ST` where they are the same image, and reports another image as left behind (#309).

## Decision

1. **A Lite material is mapped by the full shader's code after `lite_as_full`** has made what Lite does not read neutral. Curves on
   `_ShadowColor`, `_BumpScale` and `_MatCapBlend` do not reach it.
2. **Lite's second shadow is reported** where `_Shadow2ndColorTex` is set: the model's second shade is the lit colour times a tint.
3. **The emission's mask stays on the first UV set**, as the Editor shows it and our reference renders have it. Where the main texture is
   tiled and the mask does not scroll, the creator is told that an uploaded avatar may differ.
4. **A shade texture of another image keeps standing still, and stays reported.** `Toon::shade_follows_base` tells by the texture's
   index, so another image would need a flag in the format, for a case no avatar of our corpus has.

## Consequences

- No format change. Only avatars with lilToon Lite look different; those with a second shadow lose the band the leftover colours gave.
- `_TriMask` is still reported, not mapped.
