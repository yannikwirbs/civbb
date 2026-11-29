# 0135: The Vive wand's left menu button: a short press for the expression menu, a hold to calibrate

Status: accepted
Date: 2026-11-29

## Context

#177. ADR 0130 point 4 left the Vive wand without an expression-menu binding: its left menu button calibrates, the
right one jumps, the trackpad clicks run (left) and use (right), the grips make the gesture. The issue names three
ways out: a long press of the left menu button, a chord, or splitting the left trackpad's click into halves.

## Decision

1. **The left menu button is shared on the Vive wand.** A press released within `HOLD` (1 s) is the `menu` press
   (open, back; ADR 0130 point 4), counted when the button comes up. Held for `HOLD`, it calibrates once, at that
   moment, and its release does nothing. Calibration is rare and deliberate (the player stands in a T-pose first);
   the menu is opened and stepped back through often, so it gets the short press.
2. In `civbb-xr`, a profile without its own `menu` button (`Profile::menu` `None`) binds its calibrate button to a
   third action, `shared`, instead of `calibrate`; `Hold` turns its state at each sync's display time into the two
   presses, ORed into `Poses::menu` and `Poses::calibrate`. The other profiles are unchanged.
3. Not a chord (two hands, or a grip that also makes a gesture) and not the trackpad's upper half (the left trackpad
   also moves the player, so a push forward with a click to run would open the menu).

## Consequences

- Supersedes ADR 0130 point 4's last sentence (the Vive wand has no binding).
- The Vive's menu opens on release, not on press: a short press feels about 100 ms later than on other controllers.
- A press and release between two syncs is missed, as every button read by its current state is.
