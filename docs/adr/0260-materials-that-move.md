# 0260: Materials that move

Status: accepted
Date: 2026-12-27

## Context

lilToon's emission gradient and blink and scrolling textures (lilToon, Poiyomi) change with shader time (#94). We had none:
ADR 0052 point 2 baked the gradient's value at time 0 into the emission colour. This supersedes that point.

## Decision

- Format 40, all optional, so the toon extension stays version 1: `TextureSlot::scroll` (UV units per second, V down, at most
  100), `Emission::gradient` (a slot sampled at its offset plus scroll times time; multiplies by colour times alpha, as
  lilToon's blend takes the alpha) and `Emission::blink` (`lilCalcBlink`).
- `View::time` in seconds goes to the shader in the eye's `w`; material records are 176 words.
- The viewer's time is the sum of its frame steps, wrapped at 3600 s so that `f32` stays exact (a jump once an hour).
  Everyone sees their own time: nothing is synced. Parity and other still pictures are at time 0.
- The importer maps lilToon's `_ScrollRotate` (xy), `_EmissionBlink`, `_EmissionGradTex` and Poiyomi's `_MainTexPan` and
  `_EmissionMapPan` (per 20 s: `_Time.x`). A texture baked of emission map and mask that scroll apart stays still.
- Atlases leave scrolling slots' materials and gradient textures alone.

Not built: turning (warned), the second emission, gradients elsewhere, curves on any of these, Poiyomi's other moving effects.

## Consequences

At time 0 the picture is as before, except where blink or a gradient's alpha apply, which Unity showed and we did not. Moving
materials cannot be compared with Unity, whose reference pins time to 0 (ADR 0062).
