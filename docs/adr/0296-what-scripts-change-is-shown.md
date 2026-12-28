# 0296: How the client shows what scripts change on renderers and colliders

Status: accepted
Date: 2026-12-28

## Context

Scripts read and write component values (ADR 0291) that a world's package lists (ADR 0294). The client must show the
writes on a document whose meshes each hang from one node, and whose collision is its drawn meshes (ADR 0285).

## Decision

- The client fills the scripts' components from the list at load, plus each blendshape's default weight times 100.
- A node's renderer is all meshes of the document at that node. Submesh 0 takes the material given; with none the
  renderer isn't drawn.
- `MeshFilter.sharedMesh` is compared with its start value: the same shows the node's own meshes. A mesh is drawn at one
  place: its own node while that shows it, else the first node (lowest index) that names it. It takes that node's
  activity, renderer switch and materials (submesh i from the node's own mesh, submesh 0 the script's). A mesh that only
  the list names hangs from a node that is no object of the scripts (ADR 0294): that node never counts as showing it.
- Sounds: the values written in a frame count before its deeds, so a clip given and played at once is the one heard.
  `PlayOneShot` and `PlayClipAtPoint` sound beside the sources, at most 32 at once; `Stop` ends a source's one-shots. Of a
  world 8 sounds are heard at once, of an avatar 4.
- A node whose collider is off or a trigger has no blocking meshes (its children keep theirs). A node without any
  collider value goes on blocking as drawn. Switching a renderer off changes nothing about blocking.
- What nothing shows (a controller's shaking, an audio source the package lacks, texts, rigidbodies, reflection probes, box and sphere sizes, material values, a mesh two
  nodes want) are said once per kind on stderr.

## Consequences

- Two objects that show the same mesh show it once. Copies of a mesh are needed once a world does that.
- A trigger with an `Interact` can't be pressed: pressing hits what blocks. A ray of its own for pressing is needed then.
- Worlds are walked on their drawn meshes, so a mesh without a collider in Unity blocks here. Look at it with a real world.
