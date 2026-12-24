# 0186: The importer computes missing tangents with MikkTSpace; the renderer leaves a normal map out where there is none

Status: accepted
Date: 2026-12-24

Changes ADR 0027 point 2: meshes with and without tangents may merge.

## Context

A normal map needs a tangent per vertex. glTF files may leave them out ("client implementations SHOULD calculate tangents
using default MikkTSpace algorithms"), and VRM files normally do. We dropped the map in such files without a word, and the
stand-in tangent (+X) that filled gaps gave NaN where the normal lies along it (#251). A shared vertex whose triangles need
different tangents (mirrored UVs) has to be split, and the input is untrusted.

## Decision

1. **MikkTSpace through `bevy_mikktspace`** (pure Rust, no dependencies, no unsafe, `Zlib AND (MIT OR Apache-2.0)`), in the
   importer. Not our own: normal maps are baked against exactly this algorithm, and an averaging of our own would
   show at mirrored seams. Not in the shader from screen derivatives: that is per triangle, so it shades in facets.
2. **When:** last, when the materials are final (VRM and Unity materials may add or remove the normal map). Only submeshes
   whose material has a normal map, with the UV set that map reads, and only vertices without a tangent of their own. Files
   that bring tangents keep them bit for bit; meshes without normal maps get none.
3. **Splits:** the first tangent stays on the vertex, each other one goes to a copy with every stream, the skin weights and the
   shape deltas. Copies count against the importer's vertex and delta caps.
4. **Bounds.** The algorithm recurses around a vertex, compares each of its triangles with each other, and compares
   degenerate triangles with all others. So triangles with coinciding corners or numbers that are not finite are left out, and
   around one vertex only the first 128 triangles count. The crate's corrected edge sorting and vertex welding are on: the
   original's are quadratic on hostile input. 1.6 million triangles in full fans took 3.6 s (test build).
5. **No tangent** is `[0, 0, 0, 1]`, for corners MikkTSpace gives nothing for (a UV that does not change) and for meshes merged
   with others that have tangents. The shader leaves the normal map out where the tangent is missing or along the normal.

## Consequences

- Normal maps show on VRM avatars. Seed-san grows by 55 vertices, the Twist sample by 20; imports stay under 65 ms.
- Against tangents that Unity and Blender wrote, ours differ by a median of 0.24 degrees or less on five files.
- A vertex in more than 128 triangles may lack a tangent in some of them.
- A normal map that only a material-slot animation brings in gets no tangents.
