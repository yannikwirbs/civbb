# 0168: Automatic blinking and eye look

Status: accepted
Date: 2026-12-23

## Context

Design doc §7: "Fallback automatic blinking and look-at for users without eye tracking." The format carries both
(`Face::blink`, `Face::eyes`, ADRs 0006, 0012), nothing drove them (#178). Parity renders must stay as they are: Unity's
references neither blink nor look.

What the legacy platform documents (creators.vrchat.com "State Behaviors", docs.vrchat.com "OSC Eye Tracking"): eyes and
eyelids are simulated while their Tracking Control part is on Tracking, and Animation stops the simulation; eye tracking
data replaces it, and it returns 10 s after the data stops. It documents neither whom the eyes look at nor who wins when
an animation writes the blink shape or an eye bone while the part is on Tracking.

## Decision

1. **`civbb_anim::eyes`** holds the behaviour: blinks 2 to 6 s apart (0.07 s closing, 0.04 s shut, 0.14 s opening) from a
   generator seeded with the island's id; every 0.5 to 1.5 s the choice of the nearest other head within 4 m and 40
   degrees of the head's own direction, followed until it is a fifth further out, else straight ahead; the way there
   shrinks by e 25 times a second. Angles go through the range maps; shapes take the outer map for both sides (VRM 1.0).
2. **Two places.** `look_system` (client, `Avatars`, before the islands' step) advances the clock and the look from the
   heads' last placements. `Island::step` turns the eye bones after the animator and before the constraints, so that
   constraints on or after the eyes see them; the shapes are written where the renderer reads the weights.
3. **Only the viewer asks for it** (`Runtime::add_eyes`). An island whose eyes nobody advances writes nothing: parity,
   the benchmark and `frame::step` are unchanged bit for bit.
4. **The eyes are left alone** while the headset tracks them and 1 s after (a real blink hides them; the legacy 10 s would
   leave a dead stare), while the avatar's `EyeTrackingActive` entry is on, and while the animator has the `Eyes` pose part
   on Animation.
5. **An animation that writes the same shape or bone wins.** Written means away from rest: with Write Defaults on, every
   state writes every bound shape at its rest value, so "written this frame" would stop blinking on most avatars. The
   automatic part fades out as the animation moves the shape by 0.1 or the bone by 5 degrees, so nothing jumps.
6. **Each client makes up the eyes of all avatars it shows**; nothing is sent.

## Consequences

- Two people see the same avatar blink at different moments and may see it look at different people.
- A remote user's eye tracking is known only through the avatar: a synced `EyeTrackingActive`, or an animator that takes
  the eyes over. The wire pose has no such flag and no gaze; an avatar without the parameter blinks by itself for others
  although its user's eyes are tracked. A flag in the protocol's pose would close that.
- An avatar that holds its lids partly shut with the blink shape does not blink. Loops that blink by themselves at rest
  value get our blinks between theirs unless they set the pose part or have no blink binds.
- Eyelid shapes for looking up and down and one-eye blinks still have no format field.
- The numbers in point 1 are ours, not measured from anywhere.
