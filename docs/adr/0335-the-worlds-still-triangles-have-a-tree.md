# 0335: The world's still triangles have a tree of boxes, for rays and for walking

Status: accepted
Date: 2027-01-01

## Context

`WorldMesh` (ADR 0110, point 4: brute force until real worlds come) tested every still triangle for each ray and on each pass of the character. At 250,000 triangles a ray took 1.2 to 2.3 ms, the 68 rays of
the worst frame (ADR 0331) about 100 ms (#407), and one step of the player, which every frame has, 77 ms or more. Nothing in the client had an index over these triangles, and no crate in `Cargo.lock` is one. `parry3d` or a
BVH crate would bring a linear algebra library and its own ray test, with other answers at edges than ours.

## Decision

- **One tree in `controller/index.rs`**, split at the median of the longest axis of the triangles' middles, 4 triangles or fewer in a leaf. Its depth and size depend on the count alone: at most 21 levels and 21 to 29 bytes
  a triangle whatever a world holds. No surface area heuristic: it isn't needed for the target and its worst cases are worse.
- **The same answers as the loop.** The tree only says which triangles to test; the test stays. Equal distances go to the triangle added first. Boxes are wider than their triangles by what the test
  lets a ray pass over the edges. The character gets its triangles in the order they were added.
- **Made with the `WorldMesh`**, in `from_document`. The viewer calls it when it is made: at the start, and when the player goes from the start screen into an instance, before that world's first frame. It needs only the
  document, so it can move to the thread that loads a world when one is large enough to matter.
- **Scripts don't change it.** A mesh that starts to move (ADR 0285) leaves the list of runs that stand still; what the tree finds of it is passed over.
- A triangle with a corner that isn't finite, or beyond 1e12 m, is nowhere: the test overflows there and met rays at 0 m. A valid world has none before its nodes' scales are multiplied.

## Consequences

- Measured in release on the reference PC, one P core, best of three runs, while the machine was in other use (CPU 26 to 42 %). The loop is the code before, best of up to seven runs of one frame.

  | Triangles | Build | Tree | One ray | 68 rays, worst frame | 68 rays, loop | Step of the player | Step, loop |
  |---|---|---|---|---|---|---|---|
  | 124 | 0.0 ms | 2.5 kB | 0.17 us | 0.015 ms | 0.04 ms | 1.7 us | 25 us |
  | 5,000 | 0.9 ms | 0.14 MB | 0.8 us | 0.09 ms | 2.0 ms | 16 us | 3.9 ms |
  | 50,000 | 10 ms | 1.2 MB | 1.0 us | 0.09 ms | 20 ms | 11 us | 52 ms |
  | 250,000 | 56 ms | 5.2 MB | 1.2 us | 0.15 ms | 102 ms | 71 us | 147 ms |
  | 4,000,000 | 1.15 s | 83 MB | 1.7 us | 0.21 ms | 1.6 s | 42 us | 472 ms |
- The largest world the format takes, 4,000,000 triangles, takes about 1 s longer to start, 83 MB, and about 170 MB more while it is built (112 MB for the lists, about 60 MB reserved for nodes).
- Meshes that move are still gone through triangle by triangle, about 5 ns each, when a ray's box reaches theirs: pickups and doors with thousands of triangles cost what the world did. A tree per moving mesh in its node's space is the
  next step (ADR 0285 names it; #408).
- A world of very large triangles that all overlap defeats any tree: it costs what it did.
- One difference from the loop: the character's closest point on a triangle whose first two corners are equal is no number, and such a triangle anywhere in the world held a body up in the air and left no room to stand. Now it
  does that only to a body near it. Rays never met it.
