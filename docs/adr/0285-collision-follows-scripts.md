# 0285: Collision follows what a world's scripts move and hide

Status: accepted
Date: 2026-12-28

## Context

`WorldMesh` (ADR 0110) was made once from the world's rest pose, so a door a script opens still blocked and a hidden node
could be walked on (ADR 0281).

## Decision

- **Static stays static.** A mesh starts to move the first time a script changes its node or a node above it, and never
  goes back. Its triangles are then kept in the node's space and moved to the world only for a query whose box reaches its
  bounds. A world without scripts has no system for this and costs what it did.
- **Where drawn.** Each frame, before the player moves, its place is the island's matrix of the node, and it is solid
  while the node and all above it are active. A renderer that is off still blocks. No finite bounds: left out.
- **Nobody is carried sideways.** A platform lifts who stands on it (they are pushed out upwards; the snap to ground up to
  a step below follows it down); sideways it slides away under them, as under Unity's `CharacterController`, which the
  scripts were written for. A wall that moves into a player pushes them. Squeezed between two things they end up
  somewhere; whoever falls below the world is brought back (ADR 0182).

## Consequences

ADR 0281's "still collides where it was" no longer holds. Not covered: skinned meshes (left out as before), stations on
moving nodes (#337), meshes of nodes inactive at rest that no script ever touches (they block, as before). A mesh that
moves under a player costs its triangles each pass: a tree per mesh, if a world needs it.
