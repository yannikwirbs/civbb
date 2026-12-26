# 0223: The hub has an account removed from its nodes, and tokens from before that count no more

Status: accepted
Date: 2026-12-26

## Context

Removing a device or deleting an account ended its sessions at the hub, but who was in somebody else's instance stayed there, and a token
already handed out counted for up to 60 s (#295; ADR 0215's consequences). Who removes a stolen device expects it to be out. A node knows
an account and not its device: neither the token (ADR 0204) nor the seat (ADR 0213) names one. Kicks, bans (#191) and blocks (#204) need the
same from a node.

## Decision

1. **The node's admin API removes an account** from one instance (`DELETE /instances/{id}/players/{account}`) or all (`DELETE
   /players/{account}`). The player leaves at once, whether its line works, is lost or is unread: the others are told, its things go, and no
   seat is kept. Its client hears `Refused(Token)`, which is what is true: it needs a new token. The answer is 204 whoever was there,
   so a repeated call does no harm.
2. **Tokens signed before the removal count no more, later ones do.** A token expires 60 s after the hub read the node's clock for it
   (ADR 0204), so its expiry says when that was, and nothing is added to the token. The node remembers the time of the removal for 60 s;
   after that no older token is left. The instance checks it when the player is let in, so none slips past on the way there.
3. **Keeping somebody out for longer is the hub's matter:** it gives no more tokens. A node forgets a ban with a restart, the hub's database
   does not.
4. **At most 10,000 removals are remembered.** The next one makes every token from before it count no more, whoever's it is: a node that forgot
   one instead would let somebody in. Whom that hits asks for a new token.
5. **Removing one device removes the account from everywhere, its other devices too.** One account is one body per instance, and the last
   device to join has it, so mostly it is the right one. Another device comes back with a new token, the removed one gets none.
6. **The hub asks every node that has an instance** when a device is removed or an account deleted, at once, and after `civbb-hub recover` within
   a minute. As with closing (ADR 0215), a row stays until the node has confirmed, also over a restart. A device removed while a node is just being asked
   for another one is asked for again.
7. **Before it signs a token the hub looks once more whether the device is still there,** after it has read the node's clock. Otherwise a
   request that was under way during the removal would end with a token from after it.

Not chosen: naming the device in the token. The node could then remove just the one, but that is a new protocol version, and nodes would learn
which of somebody's devices they play on. Asking the node who is there and closing connections: it would miss seats and tokens.

## Consequences

- **Who removes an old phone while in an instance is thrown out too,** for as long as a new token takes. Today's client ends with "a new join
  token"; the front end (#276) should get one by itself, as after a lost seat, and only say so if the hub refuses.
- When a node confirms late, because it was away or its answer got lost, it may throw out once more who has come back meanwhile.
- #191: a kick is the call for one instance, a ban the same after the hub has noted it. #204 can use it where the instance's owner blocks.
- A node from before this answers 404; the hub logs that every minute until the node is updated.
- Changes ADR 0215's consequence that somebody inside stays, and ADR 0213's that #191 has to end the seat.
