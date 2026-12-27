# 0262: The mask VRChat gives FX, and states that zero all muscles

Status: accepted
Date: 2026-12-27

Supersedes point 4 of ADR 0194 and its section "Why the references stand although small recordings do not".

## Context

ADR 0194 left out a rule of Unity's: a motionless state with Write Defaults off sets every muscle its layer has not written to
0. With it two things would have gone wrong. VRChat's documentation (creators.vrchat.com, Playable Layers) says that an FX
controller whose first layer has no mask gets one that disables all humanoid muscles; we did not apply it. And the exporter wrote a
layer without states as such a motionless state, `(empty)`, though Unity plays nothing there.

A survey of the 13 local exports: no FX layer has a mask but Taro's, whose descriptor has one. Muscles in FX have Inuinu (`Left Hand`,
`Right Hand`: 86) and Blackbird (`Extra Locomotion`: 95). Motionless states with Write Defaults off outside FX: HAOLAN's `RestoreTracking`
and Inuinu's `FBT crouching` and `FBT prone`, all in Base.

## Decision

1. **The importer gives FX its mask** (`unity_clip::vrchat_layers`). The exporter puts the descriptor's mask on every layer, so a first FX
   layer without one says that neither is set. Exports need not be made again.
2. **Only FX layers that would move muscles get it**: a clip with muscles or a body pose, or a motionless state with Write Defaults
   off. Any mask keeps a layer from being collapsed with other toggles (ADR 0028).
3. **A lone state `(empty)` without a motion has Write Defaults on**, in what the exporter writes and, for older exports, in the
   importer.
4. **A layer in a motionless state with Write Defaults off writes the whole human pose** its mask passes: what it wrote before, the
   default for the rest. Fades follow ADR 0194's point 1. Additive layers don't.
5. **`Reference.cs` and `Baseline.cs` put the same mask on FX.** The stored references are older; sessions may not render new ones with
   the SDK (ADR 0155).

## Consequences

- Of the 844 recordings of #264, 226 that differed now agree and none got worse; the 63 left are ADR 0194's other known differences.
- Inuinu's and Blackbird's FX no longer pose the body. Their stored references (three with Blackbird_Quest) do, so parity scores their
  moving and gesture states worse. Rendered anew in a project without the SDK, with the mask, Unity's muscles equal ours in all states
  of both. The other ten avatars' views are the same to the last bit.
- An avatar none of whose clips has a muscle still stands in its rest pose, not in Unity's muscle zero: it has no muscles to write.
