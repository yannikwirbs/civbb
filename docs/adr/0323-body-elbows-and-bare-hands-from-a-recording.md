# 0323: The body under the head, elbows by the hand, and bare hands that press

Status: accepted
Date: 2026-12-31

## Context

The owner's recorded headset session (ADR 0319, #174; Quest over ALVR, Taro) was measured bone by bone, in the user's metres:

- The avatar's own eyes were 10.6 cm ahead of the headset all the time. The room scale of ADR 0125 keeps the headset above the avatar's origin and ADR 0144
  put the head's bone there without the viewpoint's forward offset. So the shoulders are too far ahead and everything in front is too near.
- The body turns after the head only past 45 degrees and then stays at that edge. Against the line between both hands it was more than 20 degrees off in 33 % of the time.
- An elbow bends to where the animated one was. That is behind a hanging arm; for an arm ahead only a small part of that direction is left, sideways and up. The
  elbow was over the shoulder-hand line in 12 to 17 % of the time and the wrist bent by more than 90 degrees, which nobody can, in 9 to 19 %.
- With bare hands ALVR tells a right controller at rest beside the joints, which was believed; and only triggers press.

## Decision

1. The head's bone sits on the headset by the whole viewpoint, forward too. Room scale keeps the head's **bone** where it rests over the avatar's
   origin, not the headset: looking around or down turns the head about the neck and moves no body.
2. The body also turns after a head that stays turned: what is past 15 degrees goes with a time constant of 2 s. Past 45 degrees it goes at once, as before.
3. Without an elbow tracker an arm bends towards the sum of two directions, each without its part along the shoulder-hand line: a pole (down, somewhat out and back)
   and where the hand's rest skeleton has the forearm. The animated elbow counts only where both vanish.
4. A controller that tells nothing (no pull, no touch) beside joints is no controller once its joints have been seen open; the first thing it tells makes it
   one again. An Index controller's joints are curled round its grip from the start, so they close nothing.
5. A bare hand presses by pinching: the tips of thumb and index finger within 2 cm, let go at 3.5 cm, never while the other three fingers are closed. A hand that holds something uses it by
   bending the index finger after it was straight.

Supersedes "straight above its origin" in 0144 point 1 and its consequence about the rendered eyes, 0125 point 2 (what room scale keeps above the origin, and that the body
turns only past 45 degrees) and 0111's bend towards the animated joint for arms. Adds to 0126, 0129, 0293 and 0306.

## Consequences

- The headset's eyes are where the avatar's own are, a little ahead of the capsule's axis.
- An avatar whose arms are longer than the user's still bends them when the user stretches theirs (Taro's are 63 cm at the owner's scale, the owner's about 55), and an arm
  straight up misses by up to 9 cm where the avatar's shoulders are lower. Hands stay on the controllers; fitting arm lengths would be a decision of its own.
- Not built: opening the menu with bare hands, asking the runtime for the source of the joints (XR_EXT_hand_tracking_data_source).
