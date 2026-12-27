# 0253: View effects are one pass, under the menu

Status: accepted
Date: 2026-12-27

## Context

Toy-box items (ADR 0217) shall change the view of who uses them (#300): colour shift, wobble, blur, pixelation, darker
edges. In a headset an effect that differs between the eyes hurts, and whatever an item does, the way out has to stay
usable.

## Decision

- **Scene, effects, UI.** The menu, names, the microphone's icon and the comfort vignette are drawn after the effects, so
  they stay sharp and readable whatever an item does.
- **An image of the pass's own.** While a look is on, the scene is drawn into an image of the target's size, format and
  layers, and one full-screen triangle writes the target. Without a look the forward pass draws into the target as
  before. The target itself can't be read: swapchain and headset images have no SAMPLED use.
- **One pass for all effects** (`civbb_render::LookPass`, multiview): blocks (the direction snaps to the block's middle),
  wobble (the direction shifts), blur (a disc of 16 taps), hue and saturation (hue turns about the grey axis in linear
  light), edges.
- **All sizes are tangents of the angle off the eye's axis**, as the vignette's (ADR 0131), not pixels or parts of the
  image: the pass turns a pixel into its direction with the view's tangents and back. Both eyes get the same effect in
  the same direction, and it lies at infinity. Reads outside the image clamp to its edge.
- **The pass is driven by a plain `Look`**, has no clock and doesn't ease anything. It takes any numbers: those not
  finite count as 0 and each is clamped to a range (constants in `effects.rs`).
- Without memory for the image the frame is drawn without effects, with one line, and it is tried again only after the
  look was off (ADR 0180).

## Consequences

- While on it costs one image of the target's size and one full-screen pass; not measured yet. Off, it costs nothing.
- The limits against strobing and too strong effects are the caller's and come with the item settings; the pass's
  ranges only keep it well defined.
- A large blur radius on a headset's resolution shows its 16 taps.
- A wobble or blur reads past the image at the rim, where the edge pixels are repeated.
