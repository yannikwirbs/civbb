# 0232: UTS2's shades without maps, and what lilToon's shadow texture lets through

Status: accepted
Date: 2026-12-26

Adds to ADRs 0224 and 0227.

## Context

Read from the shaders' sources (#315; UTS2 `release/legacy/2.0`, lilToon 2.4.1), not seen on an avatar:

- UTS2's `_1st_ShadeMap` and `_2nd_ShadeMap` are white where none is set. `_Use_BaseAs1st` puts the main texture's sample in place of
  the first, `_Use_1stAs2nd` the first's in place of the second. Each is multiplied by its own colour alone, without `_BaseColor`. We
  shaded with the main texture where there was no map, and always drew the second shade over the main texture.
- lilToon's shadow is `lerp(albedo, _ShadowColorTex, its alpha)` times `_ShadowColor`. We tinted the texture by `_Color` in the full
  shader, and ignored the alpha.

The model has one shade texture. Its second shade is the lit colour times a tint, and a shade with bands stays below the lit colour.

## Decision

1. **UTS2 without a first map shades in the flat `_1st_ShadeColor`**: no shade texture, not a white one.
2. **UTS2 has a second band only above step 0**, where it can show. Without the band its shade may be brighter than the lit colour.
3. **UTS2's second shade is the lit colour times `_2nd_ShadeColor / _BaseColor`, at most 1.** That is exact where its map is the main
   texture's image on the same tiling, by a switch or by itself. Another map, none beside a main texture, and a shade colour above
   the lit one are reported.
4. **lilToon's shadow texture is not tinted by `_Color`.** Where its alpha is neither 0 nor 1 throughout, the importer makes one texture of
   it and the main texture times `_Color`; where it is 0 throughout, the shadow is the lit colour's, as without a texture.

## Consequences

- No format change. UTS2 avatars without a shade map look flat where they are shaded, as in Unity.
- A made shadow texture costs the memory of the larger of the two, or one texel where all are alike. Clips on `_Color` do not reach
  it, it has no tone correction (reported), and an animated `_MainTex_ST` leaves it behind (reported, ADR 0227).
- Every `_ShadowColorTex` is decoded at import. As in ADR 0214, Unity can drop an image's alpha by an import setting that the file does
  not show.
- A map for the second shade would need a texture slot in the format; revisit when an avatar shows the warning.
