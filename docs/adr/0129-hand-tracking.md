# 0129: Hand tracking to Unity finger muscles, written over the animated fingers

Status: accepted
Date: 2026-11-28

## Context

#169: design doc §7 takes finger poses from controller curl data or OpenXR hand tracking. ADR 0126 left finger
muscles to the Gesture layer because no interaction profile gives per-finger curl. XR_EXT_hand_tracking gives 26
joints per hand (palm, wrist, thumb metacarpal to tip, each finger metacarpal to tip), each looking along its bone
(-Z) with +Y out of the back of the hand; SteamVR derives them from the Index's sensors, Quest runtimes from cameras
once the controllers are down. Avatars pose fingers through Unity's 20 muscles per hand (stretches and spreads), and
the legacy Tracking Control `LeftFingers`/`RightFingers` decides whether tracking or the animator owns them.

## Decision

1. **The extension is enabled when offered and the system reports hand tracking** (`Xr::hands`); a hand tracker per
   hand; `Poses::hands` holds a hand's joints only while the tracker is active and every joint has a valid position
   and orientation.
2. **Joints to muscles in Unity's default ranges** (`civbb_client::hands::muscles`): each joint's bone direction in its
   parent joint's frame splits into a bend towards the palm and a sideways angle. A stretch is `1 - bend / half span`
   (+1 straight, -1 bent by the whole span: 50 degrees per unit at the first finger joints, 45 at the others, 37.5 at
   the thumb's), a spread the sideways angle at the first joint over its range, positive apart (index and middle
   towards the thumb, ring and little away). The thumb's metacarpal against the wrist gives `Thumb.1 Stretched` (its
   angle towards the thumb side, 0 at 25 degrees) and `Thumb.Spread` (its angle out of the hand's plane towards the
   palm, 0 at 20 degrees): first guesses until a headset check (#174). The avatar's own muscle frames turn the values
   into its bones, as for clips.
3. **Tracked fingers are written over the animated ones** (`ik::Targets::fingers`, set by the tracker system each
   frame from `Trackers::fingers`, no calibration needed): after the animator, the island writes the finger bones from
   the muscles through the rig (`Rig::write_fingers`) for each hand whose fingers' pose source is tracking. A state
   that sets the fingers to animation keeps its clip; the default Gesture layer sets nothing, so tracking wins.
4. **The active source per hand**: joints, when the runtime has them, make the finger pose and the gesture
   (`hands::curled`: fingers whose stretches average below 0, the thumb by its two joints, then `vr::gesture`); else
   the controller's touches (ADR 0126); else neutral. The weight is the trigger's pull while a controller reports
   one, else the tracked index finger's bend (`hands::pull`). Peace and rock'n'roll become reachable.
5. **A hand without a tracked controller is placed by its palm**: the palm joint turned to OpenXR's grip axes
   (`hands::grip`: +X out of the left palm and into the right, -Z from the little finger to the thumb), so a
   calibration made with controllers holds when they are put down.

## Consequences

- Test `crates/client/tests/hands.rs`: joints built from known angles (open, fist, point, peace) give the expected
  muscles and gestures on both hands; the palm's grip axes; on the frame schedule a tracked fist and open hand
  replace the Gesture layer's fingers on an avatar with index fingers (checked through the rig's inverse).
- No motion range extension (XR_EXT_hand_joints_motion_range): SteamVR's default lets fingers close through a held
  controller, which suits gestures. No data source extension: the active tracker and the grip's validity decide.
- The palm sits a few centimetres from where a controller's grip would be; the hand goal shifts by that much when the
  controllers go down. Thumb constants and spread signs are guesses until the owner's check (#174).
- Tracked fingers are local only; networking them with the IK targets is the protocol milestone's.
