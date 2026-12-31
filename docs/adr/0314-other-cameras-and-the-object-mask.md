# 0314: Other cameras and the object mask of a driven run

Status: accepted
Date: 2026-12-31

## Context

A scenario (#381, ADR 0312) needs pictures of one moment from several cameras, and has to know which avatar and mesh a pixel shows: a difference of two pictures alone can't tell a blink from the body's sway.

## Decision

**A shot draws the last frame's snapshot again**, on the render thread, into the offscreen target; the simulation neither steps nor waits longer than for a picture. All shots have the run's size.

**Other cameras see the scene as another player would:** the player with its head, also in first person; no menu, names, marks, vignette or view effects, which are made for the player's own eye. A driven run
therefore always extracts the entries that otherwise only a mirror needs. A shot without a camera is the frame's own view, as drawn.

**The mask is a pass of its own** (`render::Marks`): the frame's draws once more, single-sampled, into an `R32_UINT` image, each pixel the number of its draw plus one, 0 for none. The client turns that into
island, mesh and material. The pass is made with the first shot that asks for it; nobody else pays for it.

- What the shaders discard (alpha cutoff, fading) is not marked. Blended materials mark where their alpha is at least 0.5: a faint layer leaves the pixel to what is behind it.
- An outline belongs to its mesh and material.
- A mirror's surface marks nothing: what is behind it is marked instead.

## Consequences

- The ordinary shaders, pipelines and frames stay as they were, so parity does too.
- Which material, not only which mesh: eyes often are one material of the body's mesh.
- With MSAA the mask's edges differ from the picture's by part of a pixel; scenarios draw without it.
- Only offscreen: a window's frames can't be read back.
