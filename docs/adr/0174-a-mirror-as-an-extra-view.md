# 0174: A mirror as an extra view of the frame

Status: accepted
Date: 2026-12-23

## Context

Design doc §6: mirrors are extra views in the render graph, at reduced resolution, with a LOD bias and expensive effects
off (#206). People look at themselves in one most of the evening, and it can double the visible avatars, so the Phase 1
gate scene is not honest without one. ADR 0120 fixed samples and views per `Forward`; ADR 0106 hides the player's head by
collapsing its joints before skinning.

## Decision

1. **A second pass of the same `Forward`, before the main one,** into an image that the main pass shows on the mirror's
   rectangle. Pipelines, materials and skinned vertices are shared, and views, draw records and commands go into the same
   buffers with one upload. A mesh is skinned once if either sees it.
2. **The view is an ordinary camera at the eye's place behind the mirror,** and the surface shows its image with left and
   right swapped. Two reflections cancel, so triangles keep their winding: no other culling, no second set of pipelines.
   World space stays as it is, so the light does too, and rim, matcap and specular follow from the mirrored eye. A matcap
   therefore appears swapped in the mirror like everything else.
3. **The mirror is the near plane** (an oblique projection with reverse Z). What stands behind it is clipped, without a
   clip distance or a discard in the shaders. The depth range is fitted to the view's corners.
4. **Only what the mirror's edges let through is culled for, skinned and shaded:** the culling frustum and the scissor
   are cropped to the mirror's bounds on screen. From behind, or with the mirror out of view, there is no pass.
5. **In stereo each eye has its own reflection,** by multiview into an image of two layers, with one scissor for both.
6. **The player's head:** with a mirror on, an avatar whose head is hidden is in the snapshot twice, without its head for
   the eyes and whole for the mirror. The second entry is an instance like any other, skinned only when the mirror shows it.
7. **Half the resolution along each axis** (`mirror::SCALE`), with the target's MSAA. MSAA is not one of the effects that
   are turned off: it costs little, and it is what keeps a half-size image steady. There are no expensive effects yet;
   shadows and post-processing leave mirrors out when they come.
8. **No LOD bias yet,** as nothing picks a LOD at run time (#63, Phase 3). When something does, a mirror picks by the
   distance from the mirrored eye, one level lower.
9. **One mirror per world, none inside mirrors.** A mirror's surface is only drawn by the main pass, so it is not in its own
   image. More than one needs a choice of which to draw; that comes with worlds (Phase 2), as does its cost on the world's
   budget.
10. **In the test world it is a place, not a mesh** (`world::MIRROR`, as its station is): 8 by 3 m, 3 m in front of the
    origin, nothing to walk into. It is off at the start. M, or Mirror on the menu's locomotion page, switches it. Off, its
    image is freed and the frame is the one without a mirror.

## Consequences

- `view --world --mirror off|on|near` measures it: `on` against `off` is a crowd seen twice from the same place, `near` is a
  person 1.5 m before the mirror, which fills the view, with everyone behind them.
- With an avatar's head hidden and the mirror in view, that avatar is skinned twice.
- Avatars standing in front of the mirror do not save anything in its image: nothing is culled by occlusion until #59.
- The oblique near plane spends depth precision on the distance to the mirror. Float depth has enough of it: under a
  millimetre at 100 m from an eye 1 m before the mirror.
- The resolution is a guess until it was seen in a headset and its cost measured. A fixed scale of the target also means
  a mirror far away is no sharper than one nearby.
