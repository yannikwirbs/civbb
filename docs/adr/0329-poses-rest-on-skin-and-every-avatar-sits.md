# 0329: Floor poses rest on the skin, fingers hold nothing up, and avatars with an Action layer of their own sit too

Status: accepted
Date: 2026-12-31

## Context

ADR 0108 (point 2) puts a generated pose's lowest human bone where the rest pose's lowest one is. That fails twice (#370).
Blackbird's lowest bones when sitting are wing feathers mapped as fingers: it hangs 21 cm above the floor with its lowest
skin on human bones. Lying, skin on human bones is below the bones: 33 cm at Blackbird, where it is not the body but
the tail (below), 6 cm at Megumi's legs, 5 cm at Taro's head.

Avatars that bring an Action layer (Cokoro, Inuinu, KohzieBoi, Tessakuchan) stand on a seat (#387). Their `Sit` state plays
the sitting clip, but the Action group's weight is 0 there: the platform they come from has a sitting layer below the
Action layer. The exporter leaves that one out (ADR 0042), and ours is part of the Action layer that only avatars without
one get (ADR 0108).

## Decision

1. **Fingers never hold a pose up, arms only where it rests on them.** Crawling and emotes are grounded on all human
   bones but the fingers, every other pose on the bones that aren't shoulders, arms, hands or fingers.
2. **What sits or lies on the floor rests on its skin.** For sitting on the floor, lying, dying and getting up, the lowest
   skin goes to the avatar's own ground (y 0): vertices of shown meshes whose strongest joint is a human bone outside the
   arms (every n-th above 16,384; 4,096 missed Taro's lowest by 1.2 cm), the lowest 0.1 % left out as strays. Hair, tails,
   skirts and arms may go through the floor. Dying and getting up go no lower than point 1 has them either: they start or
   end standing, where an avatar without skin on its legs (Blackbird) has its lowest skin at the hips. An avatar with too
   little such skin, or with skin farther off than 100 human scales (nonsense weights), is grounded by point 1.
3. **A sitting layer below the Action group**, in a group `Sitting` of its own above Base and Additive, for avatars with
   an Action layer of their own. It raises its group while `Seated`. Their own emotes play over it, and it shows again when
   they end. It has no floor poses: ADR 0119, point 2, still holds for those.
4. Our own Action layer goes straight from one floor pose to the other and from both to the seat (#374).

## Consequences

- Replaces ADR 0108's point 2 for generated poses; clips of the avatar's own are played as they are.
- The hips' height above a seat doesn't change: ADR 0271 fits the seat by the same clip.
- Packages, parity and the wire don't change: all of it is made when an avatar is loaded.
- Skin on helper bones that aren't human bones (Blackbird's visible legs) isn't seen.
- The strongest joint being a human bone also catches tails. Lying, Blackbird rests on its tail, not its body: on PC the
  tail's base is skinned to Chest (and its end, `tail_03`, goes 18 cm under the floor), on Quest a thin strip, probably
  the tail, to Hips (39 of 3,130 vertices below 15 cm). The body stands about 15 cm up on that peg; before, the lowest
  skin was 33 cm (Quest 50 cm) under the floor. Ostgaroa does rest on its body.
