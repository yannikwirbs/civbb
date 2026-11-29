# 0145: The VR menu's pointer: a ray and a hit dot in the panel's matrices, overlay vertices with depth

Status: accepted
Date: 2026-11-30

## Context

The owner's headset check (#174) found the VR expression menu (ADR 0130) hard to aim: it highlights the sector under
the controller's aim ray, but nothing shows the ray or where it meets the panel (#196). The overlay pass draws flat
triangles in pixels placed by a matrix per view (ADRs 0117, 0130, 0131); a ray from the controller to the panel is not
in any of its planes.

## Decision

1. **Overlay vertices get a depth.** `overlay::Vertex::depth` (the shader's spare pad word, so still 48 bytes) moves
   a vertex along its matrix's third column, in the same units as its position. The panel's matrix already carries
   the panel's normal there, scaled to metres per pixel, so a point in front of the panel is its pixels plus its
   depth in pixels. Flat UI keeps depth 0. No new matrix set, pass or pipeline.
2. **The ray** is drawn while the menu is open in VR, from the pointing hand's aim pose (ADR 0130 point 3, ADR 0131
   point 4): a strip 2.5 mm wide facing the head, white at 0.8 alpha, to the hit on the panel, or 1 m (`RAY_LENGTH`,
   in the play space's metres, so it scales with the player) fading to nothing when it misses. On a hit, a white dot
   of 5 mm radius with a dark rim sits on the panel at the hit. Both are drawn after the menu, like it without depth
   test, so they show over the scene.
3. **Poses**: the strip and dot are placed in the play space from the simulation's sampled aim and head, the same
   poses that move the avatar's hand; the eyes that see them are the late-latched ones (ADR 0127), as for the panel.
   The aim is not located again on the render thread: the ray then starts where the drawn hand is, and the
   controller's pose is predicted for the display time like the head's.

## Consequences

- Any overlay geometry can now stand off its plane (a 3D cursor, a laser for world UI later) without a new set.
- Without a depth test the ray shows through the avatar's own hand and anything between it and the eye; acceptable
  for a pointer, revisit if a headset check finds it confusing.
- If the owner's headset check shows the ray lagging the controller, locate the aim space again with the eyes
  (ADR 0127's re-read) and send it to the render thread.
