# `CIVBB_materials_toon`

On a glTF material. Replaces the material's core PBR model with the toon model (ADRs 0090, 0100): base fields plus
named features, each present or absent. The material's name, alpha mode and double-sidedness stay core glTF.
Schema: [`schema/CIVBB_materials_toon.schema.json`](schema/CIVBB_materials_toon.schema.json).

## Fields

- `order` (default 0): draw order among materials, lowest first. A material without this extension has order 0.
- Base: `base_color` (linear RGBA) and `base_color_tex`; `shade_color` (linear RGB) and `shade_tex`; `shade_shift`
  (-1 to 1, moves the light/shadow boundary) and `shade_toony` (0 soft to 1 hard).
- Features, each optional: `light_clamp` (light plus ambient clamped per channel; absent adds the ambient on top),
  `normal` (tangent-space normal map), `emission`, `matcaps` (blended in order, at most 2), `rim` (Fresnel rim
  light), `rim_shade` (darkening towards grazing angles), `shade` (strength, a second shadow and a border colour),
  `color_adjust` (hue, saturation, value and gamma of the base colour texture), `outline` (an inverted-hull pass).
- A texture slot is `{texture, uv_set, scale_offset, scroll}`: `texture` a glTF texture index, `uv_set` 0 or 1,
  `scale_offset` `[scale_u, scale_v, offset_u, offset_v]`, `scroll` (optional) `[u, v]` UV units per second added to
  the offset, for a texture that moves. Colour textures are sRGB, data textures (normal, masks, widths) linear.
- `emission` may change with time: `gradient`, a slot whose colour times alpha multiplies the emission, sampled at its
  offset plus `scroll` times time whatever the surface's UV; and `blink` `{strength, hard, speed, phase}`, which
  multiplies it by `1 + strength * (b - 1)` with `b = sin(time * speed + phase) / 2 + 1 / 2`, rounded when `hard`.

- `light_clamp.accents` `{rim, matcap, outline}` (optional, default 0 each): how far the clamped light colours the rim, the
  matcaps that add or multiply, and the outline, from 0 (as it is) to 1 (multiplied by it).
- `emission.strength` (default 1) multiplies the emission's colour; 0 is off, for a clip to switch on.

## Rules

Every texture index resolves to a readable glTF texture; `uv_set` is 0 or 1; `scroll` is at most 100 in size; at most 2 matcaps.
