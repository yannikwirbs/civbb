# 0126: Controller gestures from touches and pulls; finger muscles left to the gesture layer until hand tracking

Status: accepted
Date: 2026-11-28

## Context

#166: design doc §7 wants finger poses from controller curl data (Index, Quest Touch), and the built-ins
`GestureLeft`/`GestureRight` and their weights keep their legacy meanings; the default Gesture layer (ADR 0109) poses
the fingers from them. OpenXR's core interaction profiles give no per-finger curl: the Index profile has the trigger
(pull and touch), the grip (`squeeze/value`) and touches of A, B, stick and trackpad, the Touch profile the same with
X/Y and the thumb rest, the Vive wand a trigger pull, a grip button and the trackpad touch. Per-finger data comes only
through `XR_EXT_hand_tracking` (SteamVR derives it from the Index's sensors), which is #169. #176 needs a use button.

## Decision

1. **Per hand actions** in the one action set (ADR 0124): `trigger` (float), `trigger_touch`, `squeeze` (float; the
   Vive's grip button reads 0 or 1), `thumb` (bool, bound to every surface the thumb rests on, which OpenXR ORs).
   `Poses::fingers` is `None` for a hand whose trigger and grip are both inactive (the simple controller, a
   controller that is off).
2. **Curled fingers**: the thumb when it rests on the controller, the index finger when it touches the trigger or
   pulls it to 0.5 (`CURLED`), middle, ring and little together when the grip reaches 0.5.
3. **Gesture from curled fingers** (`vr::gesture`, thumb to little): all curled fist (1), none open (2), all but the
   index point (3), index and middle out peace (4), index and little out rock'n'roll (5), index and thumb out gun (6),
   all but the thumb thumbs up (7), anything else neutral (0); peace and rock'n'roll take the thumb either way.
   Controllers reach all but peace and rock'n'roll, which hand tracking will (#169).
4. **Weights are the trigger's pull** on both hands in VR (`Input::weights`), so the fist closes as the trigger is
   pulled (ADR 0109's blend); the desktop keeps 1 for a fist key, 0 otherwise. A hand without a controller is
   neutral with weight 0.
5. **Finger muscles stay with the gesture layer**: no profile gives per-finger curl through actions, so the issue's
   "else the gesture pose" is every controller's case. Writing finger muscles from tracked joints is #169.
6. **Use button** (#176): `interact` on the right hand's B (Touch, Index), trackpad click (Vive; also its turning
   pad) or select (simple controller), ORed into `Input::interact` before the VR system decides whether the body
   is free, so pressing it sits down and stands up as E does.

## Consequences

- `crates/client/tests/vr.rs` maps a table of touches and pulls through the frame schedule to the four platform
  values and sits and stands with the button; the bindings themselves are checked only in a headset (#174). A
  binding path a runtime does not know fails `Session::new`.
- Thresholds and the thumb surfaces are guesses until the owner's check; VRChat users expect point on Touch by
  lifting the index finger off the trigger while gripping, which this gives.
