# 0332: A tracked thumb's base turns no faster than a thumb does

Status: accepted
Date: 2027-01-01

## Context

Quest's hand tracking over ALVR snaps the thumb's metacarpal by about 30 degrees in one frame (98 times in the 99 s of a recording, #403). We passed it on.
Filters were tried on that recording (121 Hz), on the finger muscles in degrees. Steps are the thumb base's largest in a frame; delays are those of 17 real fists, half closed (90 % closed):

| filter | step | delay, median | delay, longest |
| --- | --- | --- | --- |
| none | 40 | 0 ms | 0 ms |
| low pass, 50 ms | 5.7 | 45 (66) ms | 69 (96) ms |
| one euro, 3 Hz, beta 0.007 | 6.8 | 37 (51) ms | 62 (77) ms |
| one euro, 3 Hz, beta 0.1 | 20 | 8 (9) ms | 15 (12) ms |
| 400 degrees/s, thumb base only | 3.6 | 0 ms | 0 ms |

A flip is the fastest movement there is, and the one euro filter lets fast movement through. Only speed tells a flip (3,600 degrees/s) from a thumb (99.9 % of the time below 375).

## Decision

1. The two muscles of a tracked thumb's base (`Thumb.1 Stretched`, `Thumb.Spread`) follow the joints at 400 degrees per second at most, in Unity's default ranges. All other finger muscles are as tracked.
2. It is done where the player's `Trackers` get their fingers, so others see it too. Gestures, fist and pinch read the joints as told.
3. A hand without joints has nothing to go on from: when they come back, the fingers are where they are at once.

## Consequences

- A flip takes 75 ms instead of one frame, half of it 37 ms. It can still be seen as a quick movement: the data says the thumb went there.
- Above about 50 frames a second no flip turns the thumb by more than 8 degrees in a frame.
- With controllers ALVR makes up joints that turn the index finger by up to 72 degrees in a frame when the trigger is touched. That stays; a limit of 1,200 degrees/s on the other muscles would make it 10
  and a fist at most 2 ms later.
