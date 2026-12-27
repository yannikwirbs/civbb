# 0257: An item's own image over the view

Status: accepted
Date: 2026-12-27

## Context

#300: besides the effects of ADR 0255 an item may lay one image of its own over the view. A package is untrusted, and a
turning image of fine spokes flickers at every point of the view, however slow it is.

## Decision

- `effects.image` in the item role: a texture index and opacity, size, spin, pulse, zoom and speed, all shares 0 to 1 of the
  client's most. No format version: old packages keep their bytes, an older client refuses one with an image.
- The compiler takes `file` in `[effects.image]`, a square PNG or JPEG beside the settings file; it stays a texture of its own.
- All of ADR 0255 holds for it: the own player's view only, once in the hand, times the strength, eased, ended at once by
  stopping.
- One image at a time, no blending: the one shown stays until its thing no longer counts and it has faded to none.
- It is a disc in the middle of both eyes' view (as far away as can be), at most half opaque, under names, marks, vignette and
  menu.
- Anti-flicker: an image that spins or zooms is sampled from a mip level whose longer side is at most 64 texels (a vertex's
  `level` in the overlay). The finest pattern there is 2 texels, and the rim moves at most 6 texels a second at the hostile
  maximum of spin (0.02 turns/s) and zoom (0.3 at 0.12 swings/s) together: under 3 changes a second, whatever the package's
  mips hold. Without such a level the image is held still. A still image is sampled as usual; pulsing is at most 0.12 Hz.
- The caps (`client/src/toys/image.rs`) are guesses at comfort, to be tuned in a headset.

## Consequences

- Turning and zooming images look soft. The corners of the image are cut.
- Not built: a sound of its own, a menu page, several images, a choice of place, any network message.
