# 0222: Things in the client: hands want, the node decides, and a ring shows it

Status: accepted
Date: 2026-12-26

## Context

ADR 0217 puts the state of the toy box into the node, ADR 0219 says how a hand holds an item. The client (#298) has to show it for
avatars of any size and let people take, hand over and put down on a desktop, with a pad and in VR. Requests can be refused or
dropped by the node's rate limit, and only some of them are answered.

## Decision

1. **Shown is what the node says; what a hand wants is separate.** Taking sends the request and notes the wish; nothing moves until the
   node's answer. A hand that got nothing for 2 s stops wanting. What a hand has, or waits for, without wanting it is put down again
   after 1 s, for as long as it takes. So a lost or refused request, or one that crossed another, ends in agreement without the
   protocol numbering anything, and only the newest state of a thing counts.
2. **Things are islands** like avatars, stepped after them in the same frame, so that a held one is where the hand is drawn, in every view and the
   mirror. Without its holder's avatar a held thing is not shown.
3. **The offset sent is for the holder's palm.** Its wrist is further from the palm the larger it is, so the client that takes works the
   offset out for its own size, and takes again when that changes. Others just apply it. Items keep their size whatever the holder's.
4. **What would be taken has a white ring.** VR: what the palm touches, else what the controller points at within 3 m; closing the hand
   takes, opening lets go. Desktop and pad: what one looks at, else what is near in front, in orbit view near at all; one key per hand
   takes and lets go (Q, R; the shoulder buttons). Nobody has to bend down. The reach grows with the avatar.
5. **An orange ring for both** is around what one waits for that another holds, with an open hand over it for the holder, whose controller pulses.
   Marks are drawn over the world.
6. **Items are named by their packages** where the client has them, since those are signed, else as the host's files are called; in one line,
   at most 32 letters, without characters that turn text around.
7. **A node can announce 128 things at once** (twice what an instance holds, as messages may cross) before the connection ends, and items by
   the protocol's own cap. Packages come only from the folder given with `--items`, by content id, through the loader's checks.
8. **On the desktop and with a pad, the arm that holds something is raised** by its IK target, so that the thing is upright in front of the
   face, in the player's own view as well; the others get that with the pose, as from a tracked hand. Not while lying. An avatar that takes over
   its arms for an emote keeps them.
9. **Without a node** the same page, hands and marks work on a table in the client, filled from the folder.

## Consequences

- A thing arrives one round trip after the key. On a connection where that is noticeable, a prediction could be added on top.
- The client's hand and the node's can differ for up to about 2 s after a loss; then they agree.
- Aim from the desktop is by the view's middle, which nothing marks but the ring.
