# 0249: Who rules an instance is told everybody inside

Status: accepted
Date: 2026-12-27

## Context

The page "People here" lists the players the node announces. The node keeps a blocked pair apart (ADR 0245), so an owner or moderator whom a
visitor has blocked can't find, kick or ban that visitor (#330).

## Decision

1. `GET /v1/instances/{id}/players`, for owner and moderators by the check of `GET …/mutes`: accounts and names, by name.
2. **From what the hub already has** (`Whereabouts`, ADR 0228): at most a minute old, plus the tokens given since. So it can name somebody who
   has left or hasn't arrived.
3. **Left out** is who is kept out of the instance now, so a kicked one vanishes at once, before the node has confirmed the removal.
4. **A hidden account is on it:** hiding is towards friends, and whoever is inside is seen by everybody there anyway.
5. The client shows whom only the hub names as "here a moment ago", with "Kick". It doesn't say that they blocked the reader: ADR 0245 point 7
   says the blocked one isn't told, and the words are as true of somebody who left.
6. Read when the page opens and after each deed, like its other lists.

Not chosen:
- Asking the node at once: an admin request per look, for a list whose use is rare.
- Having the node announce the blocked one to moderators: a change of the protocol, and the block would no longer hold in both directions.
- Telling the owner who has blocked them.

## Consequences

- An owner can guess a block from somebody who stays "here a moment ago".
- An owner reads who is in their instance without being there.
- The hub has to be updated together with the client, whose page fails without the route.
- Reading a page costs one request more, towards the hub's limits.
