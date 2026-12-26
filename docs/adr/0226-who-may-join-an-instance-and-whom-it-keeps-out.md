# 0226: The hub keeps an instance's type, bans and lock; a kick is a ban of five minutes

Status: accepted
Date: 2026-12-26

## Context

Every instance of a hub was invite-only (ADR 0204), and its owner could close it but not get rid of anybody (#191; design doc §12 Instance
types). Clients get in only with a token of the hub, and a node removes an account when asked (ADR 0223). Open were who counts as a friend
plus, what a kick is when a client gets itself a new token, how far a ban reaches, and what a lock does to those inside.

## Decision

1. **Four types, chosen when it is opened and then fixed:** `public` lets in everybody with an account on the hub, `friends_plus` the
   owner's friends and their friends, `friends_only` the owner's friends, `invite_only` nobody. The owner always comes in, and so does who
   used a link, whatever the type. Without a type it is `invite_only`: what every instance was, and the one that opens nothing by mistake.
   A group's instances come with groups.
2. **Friends plus goes by the owner, not by who is inside.** The hub decides it from its own database, and somebody who loses the connection
   gets back in although the friend who was the reason has left. It ends after two steps, where friends of those inside would have no end.
3. **To whom it doesn't let in, an instance does not exist:** `not_found`, as before, for every route. Who may join sees it in the list,
   which holds 200 at most: the own ones first, then those one is a guest of, those of friends, the others.
4. **A ban is a row at the hub,** which gives no more tokens and takes no link. Then it has the node remove the account from the
   one instance, until the node confirms, as in ADR 0223. The node keeps nothing. So a ban outlives a restart of either. Who is banned is told so
   (`banned`) wherever the instance would have been there for him.
5. **A kick is the same for five minutes** (`kicked`, with `Retry-After`). Removing alone would do nothing: a client whose token counts no
   more gets a new one by itself (#276). It makes no ban shorter, and the owner can lift it early.
6. **Both hold for the one instance and end with it.** Against somebody everywhere there will be blocks (#204).
7. **A lock lets in nobody but the owner.** Those inside stay, and come back within the 20 s for which the node keeps the seat, as that takes no
   token (ADR 0213). Who may join sees the instance as locked, and hears `locked`. The hub doesn't know who is inside, so whoever was away
   for longer is out until it is unlocked.
8. **Once more before it signs,** after the node's clock, the hub checks all of this, as for a removed device: a ban or lock during a request
   counts.
9. **An instance keeps out 500 accounts at most,** kicks included. Only its owner kicks, bans and locks, and not himself.

Not chosen: bans in the join token or on the node, which would need a new wire version or forget them; asking the node who is inside, for friends
plus and for the lock, which would make each refusal wait for a node; changing the type later, which has to say what becomes of those inside.

## Consequences

- **A token handed out before a lock still counts,** for a minute at most. A ban takes it back, a lock does not.
- Who ends a friendship keeps the other from coming again, but does not remove him.
- The client hears `Refused(Token)` when it is removed. Only the hub says why, when it is asked for the next token: the front end (#276) has to
  show that.
- Whoever may join can keep an empty instance open by asking for tokens (ADR 0216): with `public` that is everybody. Its owner can close it.
- Friends, and with `friends_plus` theirs, see that somebody has an instance open, and whose it is.
- The ids to kick are those that a node announces with each player (ADR 0213). Nothing gives a name for an id yet.
- Missing of #191: moderators, muting for everybody by the server, content limits, groups.
- Changes ADR 0204 point 10 and its consequence that nobody can be removed.
