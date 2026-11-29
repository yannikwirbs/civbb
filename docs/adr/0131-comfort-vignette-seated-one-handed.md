# 0131: Comfort: a vignette fixed to the eyes, seated mode as a lift of the play space, one-handed mode on one stick

Status: accepted
Date: 2026-11-28

## Context

#171 asks for the comfort modes of design doc §18: a vignette that darkens the view's edges during artificial
motion, a seated mode that stands a seated user in the world at the calibrated height, and a one-handed mode with
locomotion, turning and the menu on one controller. Settings go on the menu's locomotion page (ADR 0121) until a
settings UI exists. The overlay pass draws one triangle list with one matrix per view (ADR 0130); in VR that matrix
is the menu panel's, so nothing could draw in front of the eyes.

## Decision

1. **Matrix sets in the overlay pass.** Each overlay vertex names a set of matrices (`Vertex::space`, at most
   `SPACES` = 2 sets of one matrix per view). Set 0 is the window's pixels or the VR menu panel, as before. Set 1 is
   `overlay::lens`: the plane one unit in front of each eye, coordinates the tangents of the angles off its axis,
   made from the view's field of view (`View::tangents`). Geometry there is fixed to the head in every eye and the
   same angular size on every headset and on the desktop. No new pipeline or pass.
2. **The vignette** is a ring in set 1, drawn before the menu: clear inside the angle `50° - 25° × a` off the axis,
   fading to black over the next 20°, black out to 89°. On the desktop's narrower view (52° high) it shows only at
   the sides and corners. `a`, the vignette's amount, is the strength setting (0 to 1) times the artificial motion,
   which is the larger of the speed over walking speed and the turn rate over smooth turning's default rate, each at
   most 1. It moves towards its target at 4 per second, so it neither pops nor lags
   by more than a quarter second. Artificial motion is the motion of what the view is carried by: in VR the play
   space in the world (`Camera::stage`), so room-scale walking and the body turning after the head do not count,
   and on the desktop the player's origin, without turning, since the mouse stands in for the head. A frame that
   moves the stage more than 2 m (scaled) or turns it more than 15° is a jump (snap turn, seat, respawn) and counts as
   no motion. It is on (strength 1) in VR and off on the desktop by default (`view --vignette <0..1>`), and a radial
   control on the locomotion page sets it.
3. **Seated mode** lifts the play space: when it is turned on with the head tracked, the lift is the calibrated
   standing eye height in the user's metres (the avatar's eye height over the calibration's ratio, 1 before one)
   minus the head's height then, added to the play space's height; turning it off takes the lift away. All devices
   rise together, so IK, posture from head height (ADR 0125) and calibration see a standing user. It is measured
   once, so leaning down still lowers the head. `view --xr --seated`, and a toggle on the locomotion page in VR.
4. **One-handed mode** on one hand (`view --xr --one-handed left|right`, toggles on the locomotion page in VR): that
   hand's stick moves forward and back along the steering direction and turns sideways (snap or smooth as set, ADR
   0115); there is no strafing, and the other stick does nothing. A push of 0.9 or more forward runs. That hand's
   stick click opens the menu and goes back in it (ADR 0130's menu button too), and its aim ray and trigger point and
   press. Stick clicks become one action per hand (`Poses::clicks`, replacing `Poses::run`); two-handed, the left one
   runs as before.

## Consequences

- Further head-fixed UI (notifications, a reticle) uses set 1; world UI beyond the menu panel needs a third set or
  its own list.
- Jump and use stay on the right controller's A and B: a left-handed user without a right controller can rebind them
  in the runtime's binding UI. Revisit with a settings UI that maps actions.
- The vignette ring is coarse (48 segments) and unblended with depth; fine at the vignette's soft edge.
- The owner's headset check (#174) decides whether the defaults (strength 1 in VR, 25° clear at full) are comfortable.
