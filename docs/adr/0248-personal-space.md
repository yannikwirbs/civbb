# 0248: Personal space: who comes too close fades out

Status: accepted
Date: 2026-12-27

## Context

Design doc §16: other avatars fade out when they get closer than a distance one chooses (#329). Open were what is measured, for whom it counts,
how an avatar fades, and what it is set to before anybody has chosen.

## Decision

1. **Measured** from the own head to the line between the other avatar's root and its head, less a tenth of that line's length for the
   body around it. So a giant fades before one stands in its belly, and a tiny one that flies at one's face fades too. A hand held out does not
   count: people shake hands and hand things over.
2. **It fades** from the distance chosen inwards and is gone at 0.7 of it. What it wears and holds fades with it. Its name stays, and so do
   its voice and sounds: one still knows who stands there. Contacts have their own setting (ADR 0246).
3. **Friends may come close,** unless "Friends too" is on. As in ADR 0246 nobody is a friend before the hub has said so.
4. **As a pattern of pixels:** a draw's record holds how much of it is left out, and the shader discards that part of the pixels by a fixed
   noise over the screen. No sorting, no other pipeline, the same for every material, and an avatar that isn't faded is drawn bit for bit as before.
5. **Off until one sets it,** then kept across starts. There are only invited people so far; before strangers can join (#211) a default for
   them has to be chosen.
6. **Only what this client draws changes.** The other one isn't told.

Not chosen:
- Blending the whole avatar: its own faces show through each other, and every opaque material would need a second pipeline.
- The boxes around its meshes: arms held out make them reach far beyond the body.
- Pushing the other one away: only its own client can move it.

## Consequences

- A mesh that reaches far out of the body (a huge plane on a small avatar) doesn't fade by its own size. Hiding that avatar does it.
- In a headset the two eyes leave out different points of a surface, which shimmers while an avatar is half gone.
