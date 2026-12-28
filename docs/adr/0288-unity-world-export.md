# 0288: The Unity exporter writes the open scene as a world

Status: accepted
Date: 2026-12-28

## Context

A world is a plain model and a settings file (ADR 0284). Creators have Unity scenes (design doc: worlds are made as in
Unity). The exporter wrote avatars only (ADR 0261).

## Decision

- *Tools > CIVBB > Export world* writes the active scene, itself and unchanged, as a GLB and a TOML settings file and runs
  `civbb build <glb> --world <toml>`. No copy: copying a scene breaks references between its objects, and nothing needs
  changing. Node 0 is made for the scene and holds its roots.
- Every object but `EditorOnly` ones is a node, drawn or not, because scripts will name them by number. One mesh per
  renderer; of an `LODGroup` only level 0 (the pipeline makes its own levels, ADR 0031).
- Stations are read from `VRCStation` by field name. Rules have no counterpart in VRChat, so they are a component of
  ours, `WorldRules`.
- What the format lacks is counted and shown, not guessed: other components, lights, lightmaps, the skybox, a spawn point
  away from the origin. Colliders are not exported; where they differ from what is drawn, that is counted, because our
  collision is what is drawn.
- Not exported: animators, constraints, dynamics, contacts and other avatar data.

## Consequences

Invisible walls and collider-only floors don't block; scripts (#343 part 3), terrain, lights and several scenes are open.
