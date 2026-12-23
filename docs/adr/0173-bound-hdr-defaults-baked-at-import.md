# 0173: The converted default of an animated `[HDR]` colour is baked at import

Status: accepted
Date: 2026-12-23

Supersedes the second half of ADR 0067 point 3 (an `[HDR]` default round-trips to the saved value).

## Context

Unity passes an `[HDR]` colour to the shader as saved (ADR 0062) until an animator binds it; from then on its default
is converted from gamma like every animated colour (recorded, ADR 0067: saved 0.5 renders 0.5 unbound, 0.214 bound).
Our importer stores the saved value, and the binder's default for it renders that same value (#93). Two ways to fix it:

- The material records which fields are `[HDR]` and the binder skips `to_srgb` for them. That needs a format version, a
  migration step for `CIVBB_materials_toon`, and a Unity rule in the native model. It is also wrong where the importer
  multiplied the saved colour by a factor (emission strength, alpha, gradient): it would convert the product.
- The importer, which knows the shader family and which fields the clips animate, writes the value Unity holds into the
  renderer's material, as it does for components no curve animates (ADR 0099 point 4).

## Decision

The second. For each renderer whose emission some clip animates, the animated components of an `[HDR]` emission
(lilToon's and Poiyomi's `_EmissionColor`, UTS2's `_Emissive_Color`, the ones the importer maps) are stored as the
converted saved value times the importer's factors. A material another renderer also uses is copied first, so
renderers without such a curve keep the saved value. The native rule of ADR 0099 point 2 stays: a default is the
stored value, sRGB-encoded for an `srgb` curve. No format change.

## Consequences

- The slot's default is the saved value in the curve's units when the factors are 1, as in Unity.
- Curve values still replace the stored colour without the importer's factors, as before.
- An `[HDR]` colour mapped later to another curve field needs the same treatment (`bound_emission` in
  `unity_material.rs`).
