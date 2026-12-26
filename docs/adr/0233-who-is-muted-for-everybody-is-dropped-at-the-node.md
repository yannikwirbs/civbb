# 0233: Who is muted for everybody is remembered by the hub and dropped at the node

Status: accepted
Date: 2026-12-26

## Context

Owners and moderators of an instance could kick, ban and lock, but not mute (#313; design doc §12: "Owners and moderators can mute, kick,
ban, lock"). A mute has to hold whatever the muted player's client does, after a rejoin and after a restart of the node. Open were how a
node learns of it, what the muted one and the others see, and what becomes of the microphone when it ends.

## Decision

1. **A mute is a row at the hub,** 500 in an instance, which ends with the instance and the account, not by leaving, a kick or a ban. The
   owner mutes everybody, a moderator all but the owner and other moderators (`ruled_over`, ADR 0231).
2. **Lifting takes the same right as muting,** not only that of ADR 0231 point 2: a moderator whom the owner muted could else lift it
   himself. A moderator lifts what another one did to a visitor.
3. **The node is told the whole list, with a count of its changes,** by `PUT /instances/{id}`, which comes with every token anyway. So one
   that started anew has the list before anybody joins. The count orders what overtakes: a token's request may have read the list before a
   change and arrive after it, and an older list than the node has does nothing.
4. **A change is told at once, and again until the node has confirmed it,** also over a restart of the hub, as removals are (ADR 0223). It is
   told by the same request, which opens the instance if it isn't open: "not open" would be no answer to rely on while a token's request is
   just opening it with the list from before.
5. **The node drops the voice in the instance's actor before anything else is done with it:** it starts nobody talking and takes nobody's place
   among the twelve heard. A flag at the player says so, set when the list or the player comes, so a frame costs one comparison. What is
   dropped is counted as `muted` in the metrics.
6. **The player is told: `ServerControl::Muted`,** right after `Joined` if so, and at each change, but not by whom. The client sends nothing
   then, its microphone's icon is red, and the menu's voice page is called "Voice (muted by a moderator)" and has no control for talking.
7. **When the mute ends, an open microphone is off until its player turns it on.** Whoever is muted for an hour talks to others in the room,
   and a stranger's click must not put that on the air. Push to talk goes on as before.
8. **The others are told nothing.** No mark lights up, as no voice comes, and to avatars the player looks like one who muted himself. Owner and
   moderators see the list at the hub.
9. **Protocol version 7.** Version 6 is in no zip yet, but it is pushed, and ADR 0181 has no pushed line edited: whoever built from there would
   be cut off for an unknown message instead of being told to update.

Not chosen: the mute in the join token, which would not reach who is inside; a request of its own for one mute, which the node would have to put
in order with the others; dropping it in the clients, which the design doc leaves to each listener; muting the avatar's sounds too, which are
made by each listener's own client.

## Consequences

- A mute lasts until somebody lifts it. Nothing shows a moderator that somebody is still muted but the list; the buttons are #318.
- A hub with a mute can't use a node from before this, which answers 422: the hub logs it, and nobody gets a token for that instance. Without a
  mute it says nothing of it, and such a node goes on.
- A change that is told to a node which has started anew opens the instance there, though nobody is in it. It closes as other empty ones do.
- Naming somebody a moderator leaves a mute as it is; only the owner can lift it then.
- A node without a hub knows no accounts and has no such mute.
- Closes what ADR 0226 left of muting. Content limits and groups are still missing.
