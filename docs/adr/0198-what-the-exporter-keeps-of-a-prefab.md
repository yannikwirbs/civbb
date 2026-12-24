# 0198: The export has the root's scale, says what starts switched off, and lists what it lost

Status: accepted
Date: 2026-12-24

## Context

The full review (#256) found that the Unity exporter dropped things without a word. An avatar resized by its root, which is
common, came out in its unscaled size. A renderer disabled in the prefab was drawn, a disabled PhysBone, contact or constraint worked, and
objects tagged `EditorOnly`, which VRChat's build removes, were exported. Curves on a renderer's `m_Enabled` were bound to a slot
that nothing read.

What Unity does with a scaled root was probed in 6000.3 with the generated humanoid of `tools/unity-truth`, root scales 1, 1.5,
(1, 1, 1.2), (2, 1, 1) and (-1, 1, 1): `humanScale` and `GetHumanPose` do not change, and a clip's body pose puts the hips at the
same local position (within 7 mm where the scales differ by axis, 28 mm mirrored).

VRChat's `ViewPosition` is a distance in the world from the root, which the root's scale does not change: NDMF converts it with
`InverseTransformVector` and says so in a comment, and Gesture Manager multiplies it when it scales the root. Some other tools take
it as a point in the root's space. We have no recording (ADR 0155).

## Decision

1. The exporter writes the root's scale. Its position and rotation stay out: they are where the prefab stands in its scene.
2. The body pose (`BodyRig`) is worked out without the scale of the skeleton's topmost node. `human_scale` and
   `center_of_mass` are in those units, as Unity gives them. An animated root scale now resizes the body too, instead of moving
   the hips inside it.
3. `viewpoint` is in the space the root stands in, its scale included. `ViewPosition` is that already, so only its X is mirrored.
4. IK works with the X scale alone (ADR 0189). Below a root whose scales differ its goals are converted, so that a bone reaches
   the point asked for as it is drawn. Calibration and the eyes take the rest positions from what is drawn.
5. A mesh can start hidden (`Mesh::hidden`, `hidden` in `CIVBB_node`, `extras.hidden` from the exporter; absent is false, so
   the extension's version stays; `FORMAT_VERSION` 38). An island draws a mesh when its node is active and its renderer on
   (`Island::drawn`), and clips switch the latter. Hidden meshes don't merge.
6. The exporter leaves out `EditorOnly` objects with all below them, and disabled PhysBones, colliders, contacts and
   constraints that no exported clip switches on; the disabled ones are listed as not exported. A Unity constraint that a clip
   switches on starts inactive, and its `m_Enabled` curves drive its activity. The VRChat components have no such curve in the
   format: those a clip switches on work from the start, as before, which is listed as "disabled start of ...".
7. What the exporter leaves out and Unity would show is counted in `civbb_dropped`, so the compile report names it: transitions,
   entry transitions, exits and behaviours of sub-state machines, transitions without a target or parameter, synced layers,
   parameters with two types, object curves, a clip's Mirror and Cycle Offset, skipped state behaviours, constraint sources
   outside the avatar, blendshape frames before the last, submeshes and textures. Muted transitions are not: Unity ignores them.
   Material slot curves name the exported submesh, which moves up when one before it is left out.
8. `tools/unity-truth` has the exporter as a package and records an export of a generated avatar with what Unity shows of it
   (`ExporterCase.cs`, `crates/pipeline/tests/exporter.rs`).

Not here: playing sub-state machines by their own rules. That is a feature with an issue of its own; until then their losses are
listed.

Not chosen: baking the scale into the bones and meshes. Clips, chains, contacts and constraints would all need it too.

Supersedes "the prefab root is exported at the origin" of ADR 0038 for its scale.

## Consequences

- That a disabled VRChat component does nothing is Unity's rule for components, not a recording. A disabled collider that VRChat
  does use after all would be missing.
- A constraint that is off by its own switch and also disabled comes on as soon as a clip enables it.
- Avatars with a scaled root change size when they are exported again. Of the 13 local ones only Ostgaroa has one (1, 1, 1.2).
- If VRChat does scale `ViewPosition` after all, the eyes of such avatars are off by the root's scale.
- Below an uneven root, IK still turns hands and feet as if the scale were even, and constraints keep their approximation.
