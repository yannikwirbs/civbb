# 0144: Head and hands drive the avatar without calibration; the avatar's size and the user's height as settings

Status: accepted
Date: 2026-11-29

## Context

#197, from the owner's headset check (#174): a calibration before the body follows the headset is fatal for the
product, and no other social VR platform asks for one with head and hands only. Under ADRs 0113 point 2 and 0124
point 5 the headset drove nothing until the user stood in the avatar's rest pose and pressed calibrate; that pose
set each device's offset and the ratio of tracking to avatar metres (the avatar's eye height over the head's). A
human T-pose is not repeatable: repeated calibrations put the hands off by varying amounts, and the height measured
in it felt wrong. ADR 0125 took the stage's scale (point 1) and the posture (point 5, "before calibration the player
stands") from that calibration; ADR 0129 point 5 placed a hand without a controller by its palm turned to grip axes so
that calibrated offsets held.

## Decision

1. **The head and hands have fixed offsets, from the avatar alone** (`Calibration::new(avatar)`, made on the first
   frame showing an avatar). The head's bone sits on a headset at the avatar's eye height straight above its origin
   (room scale keeps the head there, ADR 0125 point 2), looking ahead. A hand's device is its **wrist**, in OpenXR's
   hand joint axes (-Z from the wrist to the fingers, +Y out of the back of the hand); the hand bone's offset is its
   rest rotation in the hand's own axes, which the rest skeleton gives: towards the middle finger's first joint (else
   along the lower arm), the back of the hand across the index and little fingers' first joints (else up, as palms
   face down in a T-pose). The hand bone is at the wrist.
2. **Wrists from the runtime**: the tracked wrist joint where XR_EXT_hand_tracking has joints (ADR 0129), else the
   controller's grip carried to the wrist (`hands::wrist`): the grip's axes turned back to the hand joints' (the
   inverse of ADR 0129's palm-to-grip turn) and moved 6 cm towards the arm and 2 cm towards the back of the hand.
   **One offset for every interaction profile**, not one per profile as #197 suggests: OpenXR defines the grip pose
   by the hand (palm centroid, palm normal, the axis through the fist), so runtimes already line their controllers
   up with it. The 6 and 2 cm are a first guess for the headset check; a per-profile table is added only if a
   profile proves off.
3. **Two scales, never measured from a pose.** The avatar's size is the player's eye height (`Player::eye_height`,
   ADR 0114; the avatar's own viewpoint by default). The user's standing eye height in room metres is
   `Trackers::height`: `Vr::height` when set, else an estimate that starts at the first tracked head height and
   rises towards higher ones with a 2 s time constant (`RISE`), never falling, so standing up after starting seated
   is found within seconds and a jump or a crouch changes little or nothing. Tracking metres map to avatar metres by
   `Trackers::ratio` = the avatar's eye height over the user's (1 until known), which replaces the calibration's
   ratio in the IK goals, the stage (with the player's scale), room scale, the seated lift and the posture: `Upright`
   is the head's height over the user's from the first frame.
4. **In the VR menu's locomotion page**: Bigger and Smaller multiply or divide the avatar's eye height by 1.1 (the
   desktop's `=` and `-`), My height takes the head's height now as the user's.
5. **The rest-pose calibration is for body trackers only** (ADR 0128): it sets the offsets of the tracker roles worn
   at the press (`Calibration::wear`, at the current ratio), keeps the head's and hands', and the button does
   nothing while no body tracker is tracked. `TrackingType` still follows it.

Supersedes point 5 of 0124, the head and hands and the ratio of 0113 point 2, the calibration's ratio in 0125
points 1, 2 and 5, and 0129 point 5 (a hand without a controller is placed by its wrist joint, not its palm as a
grip).

## Consequences

- Tests: `crates/anim/tests/ik.rs` (the fixed offsets: headset above the origin looking ahead, wrists along the
  arms with the back of the hand up in a T-pose; head, hands and calibrated trackers follow a scripted pose),
  `crates/client/tests/tracking.rs` (play-space head and grips reach the rest bones on the first frame with no
  calibration; calibrate without trackers does nothing), `tests/vr.rs` (the estimate rises only, the setting wins,
  the eye height setting sizes the view), `tests/menu.rs` (the size buttons), `tests/hands.rs` (grip to wrist).
- Whether the hands sit on the controllers is checked only in a headset (#174); the grip-to-wrist offset and the
  rest skeleton's hand axes are the places to tune. Avatars whose rest pose is not a T-pose and that lack finger
  bones get the "palms down" guess turned by their arm angle.
- The scale moves while the estimate rises, for a few seconds after a seated start; a user who never stands sets My
  height. The estimate and setting are per session; keeping them is the settings store's (#155).
- The rendered eyes stay above the avatar's origin, behind its own viewpoint by the viewpoint's forward offset, as
  under ADR 0125; the hands are drawn where the controllers are relative to the eyes, which is what the user sees.
- `view --trackers` scripts the headset and wrists the same way and calibrates only its body trackers.
