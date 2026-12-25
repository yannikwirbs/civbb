# 0215: A new device shows a code, an account's device takes it, and deleting an account waits for no node

Status: accepted
Date: 2026-12-25

## Context

An account had the one device it was made with (ADR 0201): who lost it lost the account, who copied its key was that person for good, and
nobody could delete an account (#277). Open were how a second key gets in without a stranger's getting in too, what the operator can do
for somebody without any device, what happens to the name, and what a deletion does about nodes that do not answer (ADR 0204) and packages
(ADR 0210).

## Decision

1. **The new device shows the code, the old one takes it.** The new one names the account and signs that with its key; the hub answers with
   a code; its owner types it on a device that is signed in. The other way round the code would open the account to whoever reads it
   off a screen or guesses it, and people stream these screens. This way a code proves nothing: it tells the hub which key is meant.
2. **It counts only for the account that was named.** So nobody can take a stranger's new device into his own account, and somebody who
   mistypes can hit only a request for his own.
3. **The code is 40 bits, for 15 minutes, once,** bound to one key; an account tries 10, then one a minute. At most 10,000 devices wait
   at once, as strangers may ask. They are not told whether there is such an account. The request is a row, not memory, so
   that the operator's command sees it.
4. **The new device learns that it was added by signing in:** `unknown_device` until then. No route tells more.
5. **All devices are equal:** each can add and remove others. An account has 10 at most and never none; the last one goes only with the
   account. A removed one's sessions end at once.
6. **A session is enough** to add, remove and delete. It lives an hour, in the memory of the process that has the key too, so a fresh
   signature would protect from nothing today. A web app (ADR 0201) would change that.
7. **`civbb-hub recover --name <account> --code <code>`** gives the account to the device with that code and removes all others: who lost
   the only device does not know who has it. The operator has to know who asks.
8. **Deleting is one transaction** and waits for no node. In it the account's instances move to a table of those to be closed, and with the
   account go its devices, sessions, friendships, unused invite codes and shares in packages. Closing the instances first, as ADR 0204
   planned, would let a node that is away hold the deletion up and leave half of an account when it stops.
9. **The hub asks the nodes afterwards,** at once and then every minute, also after a restart, until each has confirmed. A node that is no
   longer in the settings is asked when it is there again.
10. **What was on its way ends as with an ended session.** Every row refers to its account, so an upload, an instance or a sign-in that
    comes too late cannot be stored. An instance that a node opened meanwhile is closed as in point 9.
11. **Nobody gets the name for 90 days,** so nobody passes for the one who left while friends still remember. Only the name is kept, without
    the account's id. Afterwards it is free.

## Consequences

- **Somebody can be talked into typing a stranger's code,** which gives the account away. The hub cannot tell. The front end (#276) must
  say on that page what it does, before the code is sent.
- A thief with a copied key can remove the owner's devices or delete the account. `recover` helps against the first only.
- The list has no names for devices, only when each was added and last signed in, and which one asks.
- A node knows accounts, not devices. Who is inside somebody else's instance when a device is removed or an account deleted stays there until
  leaving, and a join token lives on for up to a minute.
- Avatars stay in the caches of those who met them, and rows in the operator's backups.
- An operator cannot delete an account from the command line; after `recover` its new device can.
