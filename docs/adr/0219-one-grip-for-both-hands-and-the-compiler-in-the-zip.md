# 0219: One grip for both hands, written as directions; the compiler goes into the zip

Status: accepted
Date: 2026-12-26

## Context

ADR 0217 makes items packages with a grip in the wrist frame of ADR 0144, built by `civbb build --item` from a model and a
settings file (#296). It leaves open what the left hand does, how somebody writes a grip by hand, and where a host without
build tools gets `civbb` from.

## Decision

1. **The grip is the right hand's; the left hand's is its mirror** at the item's middle plane, x = 0 (`Grip::left`). The wrist
   frame has the thumb on -X on the right hand and on +X on the left. With the same grip in both, a hammer that the right hand
   holds upright would hang down from the left. Mirrored, its head stays on the thumb's side and its front in front. The item
   itself is not mirrored.
2. **The settings file names directions, not a rotation:** where the wrist is, where straight fingers point and where the back of
   the hand looks, in the model's space. A quaternion or angles nobody writes without a tool. The back of the hand may be off a
   right angle; the fingers count.
3. **Without a grip,** the palm lies on the middle of the item's right side, thumb up, fingers forward. That fits what one takes
   from the side, and sticks, whatever the model's origin is.
4. **`civbb.exe` is in the zip.** A package is read only by the format version it was built for (ADR 0087), so the compiler has to
   come with the client it builds for. The alternative is a Rust toolchain on the host's PC. It is built apart from the client and
   the node, so that its crates' features don't become theirs.
5. **The examples are generated** by `civbb-corpus` when the zip is made (`cargo xtask pack`) and signed with a key that exists only
   for that moment. Nobody can sign anything else with it later, and every zip has another one.
6. **Nothing of an item syncs:** its cap for synced bits is 0, so a model whose state would need it is refused instead of differing
   between clients unseen.
7. **The hub refuses items** until it serves them.

## Consequences

- An item that is asymmetric in itself (scissors) can be right for one hand only; a second grip could be added, as an optional
  field and with a new format version.
- The zip grows by the compiler and its notices.
- The same `civbb.exe` also builds avatars; the zip's guide doesn't say so yet.
