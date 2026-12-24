# 0190: A lost connection is made again by the client

Status: accepted
Date: 2026-12-24

## Context

Any connection error ended the evening (#203): the network thread stopped, everybody disappeared, and only a restart of the client
joined again. ADR 0140 left this to the join flow. A line is given up after 10 s of silence, by both sides (ADRs 0148, 0171);
a node that is stopped or restarted is noticed the same way, or at once if it says goodbye. Until the hub's join tokens (#212) the
node cannot know that somebody who joins was there before: it gives a new player number.

## Decision

1. **The network thread connects again by itself**, a new QUIC connection and join each time, until it is in or the player leaves.
   The simulation, the voice thread and their queues stay as they are, and learn of it by `Event::Lost(why)` and the next
   `Event::Joined`. A first connection that cannot be made is tried again too: a node may start after its players.
2. **The waits** are 1, 2, 4, 8 and then 15 s, each less a random part of up to a half, so that a full instance does not come back
   to its node in one moment. They begin at 1 s again after a session of over 30 s. The number of tries has no limit; one costs a
   few packets. Each is a connection of its own with one join, so the rate of ADR 0178 is not touched.
3. **What ends it for good:** the player leaves; the node refuses; the node breaks the protocol (ADR 0137, #249); TLS fails, as the
   node has another certificate than the one trusted. Also `Closed`: somebody closed the instance on purpose. Also `NoInstance`
   after a restart: the node has forgotten instances that were opened through its admin API, and nobody says they will be back.
4. **Two refusals pass for one who was in before:** `Full`, as places become free, perhaps the player's own that the node still
   keeps for up to 10 s; and `Protocol` before the join, which the node also says to a client that took over 5 s to join, as on a bad
   line. The first join ends with either.
5. **The others stand still for 5 s** after the loss, then disappear. Whoever the node names again under the same number goes on
   where it stands, with the same island; the rest go as soon as the join snapshot is complete.
6. **The player stays where it is.** It gets no new place on coming back (ADR 0167 is for the first join), even if somebody took it
   meanwhile. Avatar, menu, mirror, microphone and talk mode are the client's own and don't change; the avatar is named again.
7. **When the node counts its players anew, everything kept by number is forgotten:** volume and mute (ADR 0172), the voices'
   buffers, and what a menu page opened before would set. Otherwise the mute for one person would fall on another. It has
   started anew if its clock is over 1 s behind what the client expects of it, or if the player's new number is not above its last.
   On the same node the others keep their numbers, and their settings.
8. **What one sees:** the title says "reconnecting" and why; the menu's page Voice is called "Voice (reconnecting)", in the headset
   too, and "Voice (disconnected)" once it is over.

Left out: the node's part, that a player who is back within a grace period is not told to the others as one who left and one who
came. It needs an identity (#212). Until then the others see the player go and come back, and settings they made for it are lost, as
ADR 0172 point 5 says.

Not chosen:

- The microphone's icon struck through while there is no connection. It would look muted, and then be open without the player having
  done anything, which is what ADR 0170 wants to avoid.
- Giving up on a line before 10 s. It would end stalls that ADR 0171 lets a line survive.
- Matching others by avatar and place after a restart. Anybody can wear an avatar and stand somewhere.

## Consequences

- `crates/client/tests/reconnect.rs`: both see and hear each other again 0.6 to 1.2 s after a line that was dead until it was
  given up works, and 2.6 to 3.2 s after the start of a node that was away for 5 s.
- After a longer outage it can take up to 15 s. A try listens for 10 s, so a node that starts meanwhile is often met earlier.
- If only the way from the client to the node works, the player can meet itself for up to 10 s, standing still in its own place,
  until the node gives the old connection up.
- An instance closed and opened again under the same number while a player's line is dead is told apart by the player's number only.
  That fails if more players joined the new one before it than the old one ever had; settings may then fall on others.
- A host's PC that slept looks like a restart on systems whose clock stands still meanwhile: settings are forgotten without need.
- With many players per address a limit on connections (#262) must leave room for everybody coming back at once.
