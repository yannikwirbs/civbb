# 0217: A toy box before world objects: items are packages, the node keeps who holds what

Status: accepted
Date: 2026-12-26

## Context

People who meet (#202) have nothing to do together. #285 asks for items that the host provides and everybody can spawn, hold, hand over and
put down; later wear, and use for effects on their own view. It has to work with one self-hosted node, without a hub, with
everything in the zip of `cargo xtask pack` (ADR 0181). World objects with physics and scripts are Phase 2 (design doc §11, §12).

## Decision

1. **An item is a package** like an avatar's: the same format, signature, content id, checks and loader, with a role of its own
   (`Role::Item`, `ContentKind::Item`) that holds its grip (where the hand holds it), and with smaller caps. `civbb build --item` makes one from a
   model and a small settings file. The variants are appended, so other packages stay the same bytes and `FORMAT_VERSION` stays; an older
   client refuses an item. An item is refused where an avatar is expected, and the other way round.
2. **Items travel as avatars do today:** signed by the host, in `shared/items` of the zip that everybody gets. The node reads that
   folder at its start (`items` in its settings), takes from each file the head only (content id, kind) and the file's name, and tells every client the
   list. It sends no content. A client that lacks a package, or doesn't trust its key, shows a plain box in its place. The hub can serve
   items later (#275's way).
3. **The node owns the state:** a table of things, each with its item, whose it is, and where it is: lying at a place, or held by a player's left or right
   hand with an offset. It checks each request (rate, reach from the player's newest pose, limits), changes the table and tells everybody on
   the reliable control stream; whoever joins gets the table after the players. Clients show what the node says, not what they asked
   for.
4. **A held thing costs no traffic:** each client draws it at the holder's hand, from the pose it has anyway, in a wrist frame that is the
   same for every rig (that of ADR 0144). Nothing is streamed while something is held.
5. **Handing over needs both.** A thing in somebody's hand cannot be taken away. Reaching for it (the same request as taking) marks the
   other as waiting; when the holder lets go, it goes to who waits instead of down.
6. **Letting go puts it down.** Without physics (ADR 0110) the client that lets go finds the ground below and sends the place; the
   others see it sink there. No throwing until Phase 2.
7. **Limits:** 64 items in the folder, 8 things per person, 64 per instance. The owner or the holder can put a thing away. When a player is gone
   for good (after ADR 0213's grace), their things go too, but one in somebody else's hand becomes that person's; a thing they
   held that is somebody else's lies where they stood.
8. **The host clears all.** Until there are roles (#191), the host is whoever connects from the node's own PC (a loopback address). That
   right allows this one thing and nothing else: behind a UDP tunnel everybody would have it.
9. **Protocol version 5.**
10. **Later parts** build on this table: wearing is a third place where a thing can be, only ever set by its wearer; effects are settings in the
    item that act on the client of who uses it.

## Consequences

- No new kind of file, signature or parser of untrusted input, apart from the item's few fields and the node's messages.
- Changing the items means a new zip or `shared` folder for everybody and a restart of the node.
- Phase 2's world objects replace the table by owners and synced state; the packages can stay.
- A thing somebody holds follows the pose as others see it, so it lags with the hand, which is right.
