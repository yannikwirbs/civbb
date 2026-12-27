# 0245: The hub keeps blocks, and the node keeps the two apart

Status: accepted
Date: 2026-12-27

## Context

Design doc §16: a block is enforced by the server in both directions; neither sees nor hears the other (#204). Open were who tells the node,
what the two notice, what of the toy box they still share, and what a block does outside an instance.

## Decision

1. **The hub keeps a list per account: whom it has blocked,** 1,000 at most. Two accounts are apart if either has blocked the other.
2. **The hub tells the node one account's own list,** `PUT /accounts/{account}/blocks` with a count of its changes: before it signs a token for
   that account, and at once to every node with instances when the list changes, until confirmed. The node ignores a count that is not newer.
   Lists of who has blocked an account have no bound, so they are never sent: whoever is inside has brought their own.
3. **The node keeps the two apart** in everything it sends: joins, leaves, avatars, poses, voice, what one lets the other do. Nothing in the
   protocol changes: to each the other one leaves (`PlayerLeft`), and joins when the block is lifted.
4. **Things:** one is not shown to somebody who is apart from the player holding or wearing it, or, if it lies there, from its owner. What isn't
   shown can't be taken or put away. In the hands of a third player everybody sees it.
5. **A block ends the friendship,** or an open question, and with it a moderator's right (ADR 0231 point 6) and presence (ADR 0228).
   Asking somebody who has blocked the asker gives `not_found`; asking somebody one has blocked oneself gives `blocked`.
6. **Neither may join an instance that the other owns:** to both it does not exist, links included. The owner's block has the blocked one
   leave at once; an owner who is blocked by a visitor throws nobody out. In instances of others both may be, apart.
7. **The blocked one is not told.** That somebody vanished can be guessed. Lifting a block brings nothing back but sight and sound.
8. **Without a hub there are no blocks:** a node of one's own knows no accounts. Muting and hiding, which are the client's own, stay.

Not chosen:
- The client telling the node whom it blocks (a new message): a newcomer would be seen for a moment, and it would hold only as long as each client
  of the account says so.
- The list inside the join token: up to 16 KB in a message of 16 KB, and it can't change while somebody is inside.
- The client hiding the blocked one: the other direction would be missing.

## Consequences

- An owner or moderator doesn't see a visitor who has blocked them, and so doesn't find that visitor in the list of players to kick. That needs a list
  from the hub (an issue of its own).
- A node learns whom those have blocked who come to it. Nodes are the operator's own so far.
- A blocked pair still takes two seats, and a third player may talk to somebody the other can't see.
- A hub with this needs nodes with this, as soon as somebody has blocked somebody.
- `names` (ADR 0242) stays as it is.
