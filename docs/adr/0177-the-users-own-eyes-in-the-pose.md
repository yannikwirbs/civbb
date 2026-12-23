# 0177: The user's own eyes in the pose

Status: accepted
Date: 2026-12-23

## Context

Every client moves the eyes of all avatars it shows by itself (ADR 0168) and stops when the avatar's `EyeTrackingActive` entry
is on. An avatar without that entry blinked for others though its user's eyes were tracked (#235), and on the user's own client
its eyes stood still: tracking switched the automatic eyes off and put nothing in their place. A flag alone would bring that
dead stare to everyone. The client has what is missing: the gaze (XR_EXT_eye_gaze_interaction) and, from a face tracker that
follows the eyes, the lids (ADR 0132).

## Decision

1. **Gaze and lids, not only a flag.** `pose::Eyes`: degrees to the left and up from the head's direction in half degrees
   (2 × `i8`, ±63.5), and how far the lids are closed (`u8`, × 255). While the eyes are tracked the avatar's follow them through
   `Face::eyes` and `Face::blink`, with the range maps, the smoothing and the way out for animations of ADR 0168. The
   same code moves the user's own avatar and the one others see.
2. **An optional field of the pose, not a flag and platform values.** Field bit 15, present bit 13: that it holds a value is the
   flag. Untracked eyes cost nothing. Tracked ones cost 3 bytes per update, and 5 when nothing else changed. In the platform
   values they would send those 19 bytes again with every movement of the eyes.
3. **Sent as tracked in that very frame.** Each client adds the second (`HOLD`) after which the automatic eyes return, and
   keeps the last gaze and lids until then. The sender keeps the last gaze while the lids hide it.
4. **One value for both lids,** the less closed one: `Face::blink` has no sides, and a wink shown as two half shut eyes
   is worse than none. Without a face tracker the lids are open.
5. **The avatar's own parameters win:** with its `EyeTrackingActive` on, or its animator holding the `Eyes` part, nothing of
   this is applied.
6. **The node** refuses -128 in the angles, as in the fingers. Every other value is one a client can mean.
7. **Version 1 changes in place,** as in ADR 0148: nothing that speaks it was released. View pitch, platform and parameters move
   up one field bit.
8. **No flag for the mouth.** Of the avatars without `LipTrackingActive` and `ExpressionTrackingActive` most have no
   mouth parameters either; without the voice their mouth would not move at all, so the voice goes on (ADR 0172). The rare one
   with mouth parameters but without the bools is #242; flag bit 128 is free for it.

## Consequences

- Supersedes, in ADR 0168, "left alone while the headset tracks them" of point 4, "nothing is sent" of point 6 and the second
  consequence.
- The sizes of ADR 0148 stay (153, 122, 57 and 46 bytes); with tracked eyes 3 more, 90 B/s per receiver at 30 Hz.
- With a headset that tracks only the gaze, the avatar never blinks while tracked, as before. Letting it blink by itself then is a
  matter of taste to decide with such a headset at hand; nobody has seen any of this in one.
- An avatar with gaze parameters but without `EyeTrackingActive` gets both: within the first 5 degrees (or 0.1 of a shape) its
  animation and the gaze add up, beyond that the animation has the eyes.
- Face trackers without the gaze extension move only the lids (ADR 0132 takes no gaze from their weights).
