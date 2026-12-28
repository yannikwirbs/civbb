# 0294: A world carries what its scripts may name: components, their start values and assets

Status: accepted
Date: 2026-12-28

## Context

Scripts use engine components and assets (ADR 0291), but nothing tells the script host which components an object has or what the
assets are. A module names assets by number, and the compiler of packages renumbers, merges and removes materials and textures.

## Decision

- **`World::scripts`** has, beside the module, `assets` (each a material, mesh, texture or clip of the document by index; the
  module's number is the place in this list plus one) and `objects`: for each node with components the mask of their kinds and the
  values that differ from ADR 0291's defaults, by property number. Empty lists are left out, so older worlds keep their bytes and
  `FORMAT_VERSION` stays.
- The format checks counts, indices and that numbers are finite. Which kinds and properties exist and what type each has only the
  script host knows; a value that does not fit is ignored there.
- **The exporter** writes them into the GLB as `X_scripts`, in the GLB's own numbers, and only if the scripts compiled. Every exported
  object with one of the 11 kinds is listed, since a script can reach any object. Its materials, meshes and clips are assets too, so
  that a script can read them from one object and give them to another.
- **A mesh asset is the mesh on some node**, because a format mesh hangs from one: the first that draws it, else a hidden mesh on an
  extra node, switched off, after all others. So the objects' numbers stay.
- **The compiler keeps assets as they are**: such a material or texture is neither put on an atlas nor merged nor removed, and
  meshes of listed objects keep all blend shapes, since scripts name those by index.

## Consequences

- A world with scripts gets no texture atlas for what its renderers show first. No number asks for it yet (ADR 0150).
- What a material's shader properties were at the start is not carried: a script that reads one it has not set gets 0. Which of
  Unity's property names mean something after the import is a question of its own (#351).
- The client fills in and shows components in a step of its own (#351).
