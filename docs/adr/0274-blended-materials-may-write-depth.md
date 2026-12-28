# 0274: Blended materials write depth where their source says so

Status: accepted
Date: 2026-12-28

Changes point 4 of ADR 0023 (blended draws don't write depth).

## Context

lilToon's and Poiyomi's transparent materials write depth unless changed (`_ZWrite` 1), and MToon has a transparent mode that does. A
closed glass, such as Cokoro's visor, then shows its nearest layer only. Ours showed every layer, one over the other, too bright: two of
Cokoro's outfit states were red against Unity for it (#110).

## Decision

1. `AlphaMode::Blend { writes_depth }`, from `_ZWrite` (1 for lilToon where nothing is saved, else 0), MToon 0.x's `_BlendMode` 3 and
   1.0's `transparentWithZWrite`. Plain glTF has no such thing: false.
2. The renderer sets it for each run of draws (`cmd_set_depth_write_enable`, core in Vulkan 1.3), so there are no more pipelines than before.
   Order stays as it was: by render queue, then far to near.
3. An outline does as its material; lilToon's own `_OutlineZWrite` is not read.
4. `FORMAT_VERSION` stays: the field is left out where it is false, as for ADR 0272.

## Consequences

- Avatars have to be built again to change. A build from before this ADR refuses a package that uses the field.
- As in Unity, what is drawn later behind such a glass is missing in it. The render queue decides.
