# 0216: An instance closes for good after 15 minutes without anybody in it

Status: accepted
Date: 2026-12-25

## Context

An instance stayed open until its owner closed it (ADR 0204). Forgotten ones fill the node (8 by default) and their owner's three (#279).
The hub does not know who is in an instance; the node does. Open were when an instance counts as empty, and what is left of it.

## Decision

1. **Every minute the hub asks each node for its instances** (`GET /instances` of the admin API, unchanged) and notes since when each has had no
   players. After 15 minutes it forgets the instance and has the node close it (ADR 0215 point 9). An instance that the node
   does not have, as after a restart, has nobody in it either.
2. **Only what a node says counts.** When it does not answer, or the hub was not running, the 15 minutes start anew.
3. **They start at the first answer without players,** so a new instance has them in full, and anew with each join token: who has one may be on
   the way. The note and the token go through the same database, so no token is given for an instance that is just being closed.
4. **A player whose line is lost is there** for as long as the node keeps the seat (ADR 0213), as the node counts it.
5. **Nothing is left of it.** The owner no longer sees it in the list, guests neither. Its links answer `link`, as used and expired ones do:
   for who follows one the difference is of no use. A token for it answers `not_found`.
6. **No setting,** until somebody needs another time.

Not chosen: closing it on the node only and opening it again with the next join. Links would go on, and it would free the node, but not the
owner's three, and nobody would ever clean up those lists.

## Consequences

- **A link lasts as long as somebody is in the instance or comes every 15 minutes,** whatever its own time says. Inviting for tomorrow
  needs an instance that lasts (#191). The front end (#276) should say so where it offers a time.
- It takes up to 17 minutes. Who asks for a token every few minutes keeps an instance open without joining, as by staying in it.
- Instances on a node that is no longer in the settings stay until their owner closes them.
- An answer to an opening that got lost leaves nothing on the node: the hub has it closed too.
- A node is asked once a minute; that it is away goes into the log once, not every time.
