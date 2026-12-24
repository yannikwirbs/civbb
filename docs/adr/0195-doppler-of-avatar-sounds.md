# 0195: Doppler of avatar sounds: from the smoothed change of distance to the player's head

Status: accepted
Date: 2026-12-24

## Context

Sources carry Unity's Doppler level (ADR 0162), which ADR 0169 left unused (#237). Unity's manual says only that the level is how
much of the effect applies, in proportion to the spatial blend (Audio Source reference, 6000.3), and that 343 is the real
speed of sound in metres (Audio Manager, 3.5). It gives no formula, so we take the physical one. A speed has to be taken from
positions that are not made for it: remote poses out of a jitter buffer, teleports, a camera that swings, frames of any length.

## Decision

1. **Formula:** `speed = pitch * (1 - level * spatial_blend * v / 343)`, `v` in m/s being how fast the distance grows. That is a
   sound arriving late by `level` times its way. Source and listener count alike. The formula for a moving source,
   `1 / (1 + v / c)`, gives the same interval between coming and going, and at a run (4 m/s) differs by 0.2 cents. Ours cannot blow
   up, and what a sound loses going away it makes good coming back.
2. **The listener is the player's head,** not the camera: its avatar's head bone, else its origin; the ear of ADR 0165 only
   without an avatar. So the third-person camera may swing at 30 m/s, and one's own sounds hardly change their distance.
   Loudness and direction still follow the camera.
3. **The velocity** (`sounds/doppler.rs`), per source in every frame, whether it plays or not:
   - The change of the distance over the frame's time. 0.25 m are added at a right angle, so that a source passing through the
     head turns from coming to going gradually.
   - The median of the last five frames. A jump of one or two frames is thrown away whatever its size: teleports, respawns, seats,
     snap turns, late frames. No threshold has to tell a teleport from a fast throw.
   - Smoothed over 0.1 s. A new avatar, or one swapped or reset, starts at 0.
4. **Bounds:** at most half up or down (171 m/s at level 1, 34 m/s at level 5), then the speeds of ADR 0169 (1/16 to 3). The
   limits of packets per wake-up and of loudness are untouched: decoding is no dearer than at pitch 3, and playing faster
   makes nothing louder.
5. **The clip's place stays with the clock,** the same on every client, and with it what counts as playing for the animator. Only
   what is heard falls behind, by at most `level` times 25 m / 343 m/s (73 ms at level 1) for each way out of earshot;
   nothing pulls it back. How far is added up, and an ended clip is handed on for that much longer, so its end is heard.
   A sound that comes back into earshot starts where the clock is.
6. **The player glides:** the speed changes evenly over each decoded packet (20 ms) instead of stepping, and the resampler makes a new
   filter only when its cutoff is off by more than 2 %, as making one for every change may cost more than decoding (not measured).

## Consequences

- Measured in tests: a source at 15 m/s and level 2 is heard within 0.6 % of the formula's pitch before and after. Remote poses with
  up to 150 ms of jitter and 10 % loss are 0.2 cents off at level 1. One's own music on hips and head stays within 0.1 cents
  while walking, running and teleporting, on a swinging hand within 3.
- The pitch comes late: about 0.11 s from the smoothing and up to 0.08 s queued. At 15 m/s the middle of the glide is heard
  when the source is 2 to 3 m past.
- A sound that starts within 0.2 s of its avatar's appearing glides to its pitch.
- In orbit view with an avatar, the pitch follows the avatar's movement, not the camera's.
- Repeated teleports add up in point 5: a long song may run some tenths of a second behind its dance. If that is ever heard, a
  correction of a few cents would close it.
- Voices have no Doppler. Not compared with a recording of Unity's.
