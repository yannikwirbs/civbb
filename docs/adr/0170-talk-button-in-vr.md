# 0170: The talk button in VR, and the microphone's state fixed to the view

Status: accepted
Date: 2026-12-23

## Context

#230. ADR 0161 put push-to-talk and the mute on the T key, which a player in a headset cannot reach. The left menu
button and the right system button of Touch belong to the system (ADR 0143). Index and Vive have no free button. The
microphone's state was in the window's title only. The case to avoid is an open microphone that its owner takes for
muted.

## Decision

1. **One `talk` input that works with the menu closed,** the same as the T key: held to talk (`push`), or a press mutes
   and unmutes (`open`). Not a menu entry: opening a menu to say a sentence is too slow.

   | Controller | Talk |
   |---|---|
   | Touch | left X |
   | Index | pressing either trackpad (`trackpad/force`, which the runtime turns into a button) |
   | Vive | the right trackpad's click in its upper part |
   | simple | left select |

2. **The Vive's right trackpad is shared** with the use button (ADR 0126). A click that begins 0.3 or more above the centre
   talks until it ends, wherever the thumb slides, and does not turn the player meanwhile. A click elsewhere sits down or
   stands up. The left trackpad also walks, so ADR 0135's objection to splitting that one does not apply here.
3. **Not the right stick's click on Touch,** though it would leave the left thumb on the stick: it is easily pressed by
   accident while turning, and in `open` mode that would unmute.
4. **The state is an icon fixed to the head,** 27° off the look, down and to the left, 3.7° across: a bright green disc with
   a microphone while the player is sent, a dim one with the microphone struck through while not. Shape and brightness tell
   them apart, not colour alone. It shows what the voice thread was told in that frame, not the button. The window shows the
   same icon. With voice off there is none, and the button does nothing.
5. **A third matrix set in the overlay pass** (ADR 0131 point 1): one plane a metre ahead of the head, shared by both eyes.
   The vignette's set is a plane per lens, on which an icon would appear double on headsets with outward-turned displays
   (Index).
6. **No frames, no voice:** while the OpenXR session is not running, nothing is sent in either mode, as nobody sees the
   icon then. The next frame restores what was set.

## Consequences

- On Touch, push-to-talk takes the left thumb off the stick, so walking stops while talking. Who wants both uses `open`, or
  rebinds in SteamVR. On Index and Vive the right thumb talks while the left one walks.
- One-handed mode (ADR 0131) has no talk button with a right Touch controller or a left Vive wand alone. An entry on the
  menu's voice page (#225) can cover these.
- On the Vive, sitting down now needs a click in the middle or lower part of the pad.
- Bindings and the icon's place have not been tried in a headset; how SteamVR turns the Index trackpad's force into a
  button is its own threshold.
