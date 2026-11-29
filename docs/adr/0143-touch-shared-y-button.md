# 0143: Touch controllers share Y for the menu and calibration

Status: accepted
Date: 2026-11-29

## Context

ADR 0124 binds `calibrate` to the left menu button on Touch, and ADR 0130 point 4 binds `menu` to the left Y.
In the owner's headset check (#174, a Quest over ALVR into SteamVR), the left menu button opens SteamVR's
dashboard and never reaches the application, so the player cannot calibrate. Without calibration nothing on
the body follows: hands, gestures, crouching and lying down, sitting. The Quest's right menu button is the
system's. Every other Touch button already has a job (A jump, B use, X and the sticks' touches curl the thumb,
stick clicks run and open the one-handed menu).

## Decision

Touch uses ADR 0135's shared button, with Y: a short press (released within 1 s) opens the expression menu and
goes back in it; holding it 1 s calibrates once. The left menu button is no longer bound. This supersedes, for
Touch, the calibrate binding of 0124 and the "left Y on Touch" of 0130 point 4.

## Consequences

- Opening the menu on Touch now happens on Y's release, not its press (as on the Vive wand).
- Runtimes that do pass the left menu button through (Oculus's own OpenXR runtime) lose it as a second way to
  calibrate; one button for both is simpler to explain.
- Users can still rebind in SteamVR's binding UI; the suggestion is only the default.
