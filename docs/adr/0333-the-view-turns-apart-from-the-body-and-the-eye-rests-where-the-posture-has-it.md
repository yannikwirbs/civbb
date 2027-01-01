# 0333: The view turns apart from a body that is held, and the eye rests where the posture has the head

Status: accepted
Date: 2027-01-01

## Context

At the desk one could only look up and down on a bench or in a floor pose (#371), and the camera stayed at standing height when crouching, lying or sitting (#373). Both were decided so: ADR 0106
point 5 (a fixed eye, so that walking doesn't bob), ADR 0114 point 5 and ADR 0119 point 3 (only the view's pitch moves). The head is 0.2 to 1.5 m from its standing place in those postures.

## Decision

1. **A view yaw beside the body's.** `Player::aside` is how far the view is turned from the body, to the left. It moves only while a station or a floor pose holds the body; otherwise the mouse turns the
   body as before. In first person and orbit it stays within 90 degrees to each side; in third person the camera goes all the way round.
2. **The head goes along,** shared with chest and neck as the pitch is. Past 90 degrees it turns back towards straight ahead, so it never flips from one side to the other behind the back, and it faces a
   camera that stands in front.
3. **Getting up starts from the view's yaw:** the body turns to where one looks, and it turns under the eye: neither the view's direction nor the eye's place jumps.
4. **Others see it:** the pose on the wire has `aside`, protocol 11.
5. **The eye rests where the posture has the head.** For crouching, lying prone, a seat, sitting on the floor and lying, the avatar's own animator is run once, standing still, and its viewpoint is carried
   along with the head bone. The view glides there in about 0.2 s. Standing has no offset.
6. **The view takes nothing else of the head's motion:** no walk cycle, no breathing, no emote, no roll or turn of the head. Motion the user didn't ask for, in the whole picture, makes people sick; one short
   glide after a key press is motion they asked for.
7. **Not in a headset.** There the head is the user's: no offset, no `aside`, and the stick doesn't turn a held body, as before.
8. The eye stays above the floor, and a wall between the body and the eye stops it.

Supersedes ADR 0106 point 5 where it has one eye for all postures, and "only the view pitches" in ADR 0114 point 5 and ADR 0119 point 3.

## Consequences

- A pose the user picks in a menu of the avatar's own, or an emote, doesn't move the eye.
- An avatar whose animator doesn't crouch keeps its standing eye.
- What the desktop's player points at (buttons, things, bones) starts at the same eye, so it stays what is in the middle of the picture.
- Everybody needs a build with protocol 11, and nodes the image `wire-11`.
- Measuring the postures takes 7 to 70 ms per avatar (release), on the I/O pool while the player's own avatar loads; others' avatars are not measured. No frame measures or waits for it: an avatar chosen on
  the start screen is worn as soon as it is here, and until it is measured the eye stays where it is, then glides.
- An offset of more than twice the viewpoint's height counts as none.
- The aim starts at the camera's eye, with the avatar's viewpoint ahead of its feet, which was left out before: looking aside, the ray would run beside the picture's middle.
