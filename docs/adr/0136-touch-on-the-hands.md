# 0136: Touch on the player's hands: built-in hand receivers on the player's island, a pulse when a touch starts

Status: accepted
Date: 2026-11-29

## Context

#179, the second user of controller haptics (ADR 0133 point 4): a controller should vibrate when another avatar
touches the player's hand (a high five, a hand on a head). The contact pass (ADR 0017) knows senders and receivers,
not hands, and an avatar's own receivers are its author's: few sit on the hands, and their values do not say whose
sender touched them. Every humanoid avatar exported from Unity carries standard senders with broad body-part tags
(ADR 0061).

## Decision

1. **The client adds two receivers to the player's island only**, not to the avatar's content: one per humanoid hand
   (left, right; avatars without both hands mapped get none). A sphere over the palm: centred halfway from the hand
   bone to the middle finger's first bone, its radius three quarters of that length; without that finger, on the hand
   bone with an 8 cm radius at rest. Like every contact it scales with the avatar.
2. **Others only, broad tags.** `allow_others` and not `allow_self` (the player's own hands, head and authored senders
   never count), subject to the receiving owner's permits like any receiver; tags `Finger`, `Foot`, `Hand`, `Head`,
   `Torso`, one of which every standard sender sends. Constant, local only, writing no parameter. A sender with only
   custom tags does not count.
3. **A pulse when a touch starts**: a hand untouched in the last pass and touched in this one asks `Haptics` for
   `TOUCH_PULSE` (15 ms, amplitude 0.4) on that hand. Holding a touch is felt once; no proximity scaling.
4. Only with a headset (`Runtime::add_headset` adds the system, after the contact pass). The receivers are added the
   first frame the player's island is known (`Island::feel_hands`, a copy of the model's rig with the two appended;
   the island's contact state starts afresh then) and count from the next pass.

## Consequences

- glTF and VRM avatars without standard senders cannot touch the player's hands until senders are generated for
  them (ADR 0061's consequence).
- The player's island runs two more receivers; other islands none.
- Not felt in a headset yet (#174). If a single pulse is too little, a continuous weak one while touching can follow.
