# 0282. Text in world scripts

- Status: accepted
- Date: 2026-12-28

## Context

World scripts (ADRs 0279, 0280) could make text of strings, chars, bools and integers only. Worlds show numbers with `ToString`,
format strings, interpolation and `string.Format`, and players compare what they see with VRChat, which runs Unity's Mono.
.NET prints floats otherwise (up to 9 digits).

## Decision

- **Floats as Unity's Mono prints them:** the exact value of the float rounded to 7 significant digits, a half away from zero.
  Everything, also `F2`, works on these 7 digits, so it rounds twice (1234567.5 gives `1234568.00`). Checked against 600,000
  floats of Unity 6000.3's Mono without a difference; `tests/scripts/float-text.txt` holds 2,043 of them.
  `ToString()`/`G` is scientific above exponent 6 and below -4 (`1.234568E+07`, `1E-05`).
- The digits are computed exactly: a float is `m * 2^e2`, so limbs of base 10^9 times 5 or 2 are enough, no big division.
- **Integers** as .NET prints them: `D`, `X` (two's complement at the type's own width), `N`, `F`.
- **Custom formats** of the shape `[#,]0..0[.0..0#..#]` only.
- **Formats are constants**, parsed at compile time; `string.Format` becomes pieces and arguments like an interpolation, each
  argument evaluated once, left to right, before anything is put together. No boxes and no `object`.
- Refused with a place: a format that is not constant or not of these, `g`, alignment, an `object[]` for `string.Format`, a
  format provider, `[Flags]` enums, structs without a `ToString()`.
- **Enums** print their name, else the number; of two names for one value, the one .NET 6 picks (quicksort of the values when
  out of order, then binary search).
- `Vector2`, `Vector3`, `Quaternion` and `Color` have Unity's `ToString()`.
- **The culture is the invariant one** whatever the player's PC says. Unity would print `3,14` on a German PC; a world must
  show the same to everyone.

## Consequences

- A script that prints floats differs from the same script under .NET, so tests that compare with .NET use only floats whose
  text is the same on both.
- Each float's text allocates a few hundred bytes, freed after the frame.
- `foreach`, `switch`, `?.`, `??`, statics and boxing stay refused.
