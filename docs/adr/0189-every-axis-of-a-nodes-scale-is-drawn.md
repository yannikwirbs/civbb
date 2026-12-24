# 0189: Every axis of a node's scale is drawn; the bones are still moved with one

Status: accepted
Date: 2026-12-24

## Context

`Pose` holds one scale per node, the X component (ADR 0015's last consequence), and drawing used it too (#253). Scale
(-1, 1, 1), the usual way to mirror an accessory, drew it upside down and back to front, scales and curves on Y or Z did
nothing, and Megumi's hair (a bone scaled 1.10, 0.71, 1.10) was up to 15.3 mm off at rest.

How Unity 6000.3 draws such meshes was recorded (`tools/unity-truth/Assets/Editor/Scales.cs`, 18 cases; the same with CPU,
GPU and batched skinning):

- Vertices follow the full product of the transforms, shear included.
- A rigid renderer's normals are turned by the inverse transpose of its matrix, a skinned one's by the plain bone matrices.
- Winding, and the sign of bitangents with it, flips with the determinant of the renderer's transform; of the root bone's,
  for a skinned renderer that has one. Mirroring other bones flips nothing. glTF says the same of the mesh's node.

## Decision

1. What is drawn uses world matrices with every axis (`civbb_core::math::world_matrices`), kept beside the `Pose`s by an
   island (`Island::matrix`) only in frames where some node's scales differ by over 1e-4 of themselves. Other islands pay for
   the check only. Skinning, culling, the parity tool's bounds and the world's collision triangles use them.
2. The solver, IK, constraints and contacts keep `Pose`. After a step, the positions in `Island::world` are taken from the
   matrices, so contacts, sounds, the view and the hidden head are where the bones are drawn.
3. The importer settles the rest at compile time, for the rest pose (`gltf_import/scale.rs`): it reverses the triangles and the
   tangents' handedness of mirrored meshes by Unity's rule, and changes the normals of rigid meshes on unevenly scaled nodes
   so that the plain matrix turns them right. Merging, shaders and pipelines need nothing new.
4. The exporter writes the root bone as the skin's `skeleton`. Unity does not ask that it lie above all joints, as glTF does; our
   GLBs are an intermediate format, and other readers ignore the field.

Not chosen:

- Baking the difference between matrix and `Pose` into vertices and inverse bind matrices: wrong as soon as a bone below an uneven
  scale turns or a scale is animated on one axis.
- The inverse transpose in the skinning shader: costs every vertex and differs from Unity for skinned meshes.
- Flipping the winding per draw: a merged mesh holds mirrored and other parts.

Supersedes, for drawing, ADR 0015's "non-uniform node scale is approximated by its X component" and, in ADR 0077, the culling
radius "scaled by the matrix's longest column", which is too small for a sheared matrix: it is now the length of
the matrix's row for each axis of the box. ADR 0017 point 3 keeps its uniform scale, at the drawn position.

## Consequences

- An avatar with uneven scales costs about 5 µs more per step for 331 nodes (preliminary, busy PC); others about 0.04 µs.
- Below an uneven or mirrored scale the solver still sees bones elsewhere than they are drawn, with lengths by the X scale: the
  turns it finds are applied to the drawn hierarchy, so the rest shape is right and the sway approximate (#254).
- An animation that mirrors a part only while it plays shows its inside where materials are single-sided, and a rigid part whose
  scale is animated unevenly keeps the normals of its rest scale.
- A skinned mesh with only some bones mirrored shows those parts inside out, as in Unity.
- Avatars exported before this have no `skeleton`: their skinned meshes go by the renderer's node. None of the 13 local exports has a
  mirrored node.
