# 0225: Worn items fit a part of the body, measured on each avatar

Status: accepted
Date: 2026-12-26

## Context

ADR 0217 leaves wearing as a third place where a thing can be, set by its wearer only (#299). Avatars differ in size and in
proportions: a child with a huge head and a giant with a small one both have to look right in the same hat, for everybody who
sees them, and nothing may be streamed. Avatars don't say how large their heads are.

## Decision

1. **An item says which part of a body it fits, not which bone:** head, face, back, hand or hips, with where that part's point is in the
   item (the top of the head, between the eyes, the skin between the shoulders, the wrist, the middle of the hips), its axes, and how
   wide the part is that it fits as it is. An item without this is only held. Format version 39.
2. **Every client measures the avatar itself,** once when it loads it: at rest, from the outside, along a few lines against the triangles
   that show. The middle of what the lines find counts, so that a strand of hair, ears or a ponytail don't. The skeleton alone doesn't
   have the size of a head, and asking creators for it would leave out every avatar there is. All have the same package, so all come to the
   same place, and the wire has nothing of it. What can't be measured falls back to a share of the eye height.
3. **The item is scaled by the part's width** (evenly, as islands are) and follows the bone; held or lying it has its own size.
4. **The wire has the part and an adjustment** of seven bytes: shift in widths of the part (half of one at most), turn (45 degrees per axis)
   and size (half to double). It means the same on every avatar, and its bounds are those of its numbers, so neither the node nor a client has
   to check them. Protocol version 6.
5. **The node's rules:** one puts on only what one has in a hand already, one thing on each part (six with both hands). Nobody can take it
   off another; its owner can put it away, as with a held thing. It stays while a seat is kept, and through a change of avatar. Who
   leaves for good drops what is somebody else's, and what others wear of theirs becomes theirs. The node doesn't know what an item is made for: a client shows
   one on a part that it isn't made for standing on that point.
6. **In first person** what is on the player's own head or face is not drawn, except in the mirror, as the head itself.
7. **The menu** has a page per part with a fixed set of controls, so that nothing moves under the pointer: put on, take off, seven dials.
   What was on the part already comes off. The
   wearer sees a dial's effect at once, the others at most every 0.3 s, as the node takes few requests. A thing held in one hand goes onto the other. In VR a hand also takes it off the head or the face by
   touch; elsewhere a hand at rest would brush against it.
8. **Dressing somebody else isn't there,** not even with leave: it needs a question and an answer in the protocol and the menu.

## Consequences

- A hat stands on hair as others see it, but through ears, horns or a hat that is part of the avatar.
- The measurement can be changed in the client alone; until everybody has the new one, people see the same hat a little differently.
- An adjustment is forgotten when the thing comes off.
- Items have one scale: a belt fits the width of a body, not its depth.
- Another part of the body is a new number in the format and on the wire.
