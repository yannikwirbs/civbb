# 0331: A hand means what its ray passes closely, and keeps it for a moment

Status: accepted
Date: 2027-01-01

## Context

ADRs 0293 and 0306 have a hand mean the first triangle on its ray. In the owner's second headset session (#174, #402) that was too strict: of 15 pinches at the red button one would have pressed it.
The rays passed it by 0 to 29 degrees at the pinch, mostly much closer just before: pinching moves the ray, and the target was often on for only 0.02 to 0.2 s. Fists and pinches that meant
nothing were 17 degrees or more beside everything, except pinches done in front of the button.

## Decision

In the headset, for what can be pressed and for pickups:

1. What the ray meets itself wins, as before. If that can only be taken, the trigger means nothing, and the other way round.
2. Else the nearest by angle within 8 degrees: the point of its rigid meshes' boxes that is closest to the ray, within reach and in sight of the hand. A pickup is held at that point. Where that point is hidden (a thing sunk into a wall: it is inside the wall), the same point moved to the box's side towards the hand is tried; a thing wholly behind a wall stays hidden. One search looks for the 4 nearest meshes at most, each with one or two sight rays, so things hidden nearer the ray don't cost the one in sight its turn until there are 4 of them.
3. What was meant last stays meant for 0.3 s after the ray lost it, if it can still be pressed or taken and is in reach and in sight.

At a desk nothing changes; nor does it for the menu, for toys (they have 11 degrees of their own, `OFF` in `toys/reach.rs`) and for hair.

## Consequences

- On that recording 8 of 15 pinches press the button (1 before). Of 35 fists and pinches during the exercises 7 mean something (0 before): pinches whose ray was at most 6.6 degrees beside the button at the pinch or just before, as they were done in front of it.
- A sight ray goes over all the world's still triangles, about 8 ns each. At worst 68 rays a frame: two hands, trigger and fist each, with one direct ray, 8 for what is near and 8 for what was meant last. That is 0.07 ms in the test world and over 0.3 ms from about 550 triangles on, until rays have an index (#407).
- The ring shows what is meant, so it also shows beside the ray, and two hands ring more often.
- Boxes are larger than what they hold: a pressable arch is also meant by a ray through its opening.
- A hand that would grab a bone if it closed (hair, a tail, a skirt; #261) means no pickup that is only near its ray: what the hand touches comes first. A pickup the ray meets still goes before the bone, as before.
- The angle and the time come from one person's session with one headset.
