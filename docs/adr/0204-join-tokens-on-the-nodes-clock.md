# 0204: Join tokens are 152 signed bytes that expire on the node's own clock

Status: accepted
Date: 2026-12-24

## Context

The hub opens instances on nodes and lets accounts into them (#274; design doc §12 Join flow, §12b). The design doc wants a
short-lived signed token (PASETO), which the node checks by itself. It leaves open what the token is bound to, what makes it count
once, what happens when clocks differ or the node starts anew, how the hub reaches a node (ADR 0157 point 4), and who may invite.

## Decision

1. **A token is a fixed 152 bytes** (`civbb_protocol::token`, `docs/spec/protocol.md`): node, run of the node, instance, account, a
   random id, expiry, and the hub's Ed25519 signature over a purpose and these. PASETO v4.public is the same signature around JSON
   and base64: a new dependency, a second parser of untrusted text and date handling, for one issuer and one reader who share a
   crate and a protocol version. The purpose keeps the signature from meaning anything else. The hub is bound by its key: a node
   knows one.
2. **It expires on the node's clock,** 60 s after the hub asked. For each token the hub first asks the node to have the instance
   open (`PUT /instances/{id}`), and the answer carries the node's clock (ADR 0148) and its **run**, a random number of this start.
   So neither PC's date matters and no slack is needed. The node refuses an expiry more than 60 s ahead.
3. **It counts once.** The node keeps the ids of used tokens until they expire. A restart forgets them, but every token from before
   names another run. A token is used up when it is checked, also if the instance is full.
4. **The node is its certificate's hash,** so a token shown to one node is of no use to it at another.
5. **A node with a `hub_key` lets nobody in without a token,** into the instances of its own settings too. Without the key it works
   as before. A refused token closes the connection, so each signature check costs a stranger a handshake.
6. **`PUT` carries the hub's key and the node's hash,** and the node opens nothing if either is not its own. Otherwise a forgotten
   `hub_key` would leave the hub's instances open to everybody who guesses a number.
7. **The hub reaches a node's admin API in plain HTTP,** on the same PC or through a private network or tunnel; it warns about other
   addresses. Nodes, their addresses, admin tokens and certificates come from its settings only.
8. **The hub's answer to a client** holds token, address and certificate (DER), and the client trusts only that certificate. So
   `--cert` goes, and nodes keep their self-signed ones.
9. **The key for join tokens is a file of its own** (`join.key`) and signs nothing else. Packages (#275) get another: clients
   everywhere trust that one, only nodes this one.
10. **Until instance types (#191) every instance is invite-only.** Its owner makes links: a code (as ADR 0201's, stored as a hash)
    for 1 to 100 accounts and up to 7 days. Using it makes the account a **guest**, who gets tokens until the instance closes. So a
    reconnect uses nothing up. The link people pass on is `https://<host>/join#<code>`: no server is sent what follows `#`.
11. **A new instance goes to the first node in the settings that takes it.** Choosing a node (design doc §12b) comes with community
    nodes. An account has three open at most. The hub's database is what counts: a node that lost its instances gets each one back
    with the next join.

## Consequences

- No join while the hub or the way from it to the node is down; those inside stay.
- A client that loses a connection cannot come back by itself, unlike ADR 0190: its token is used up. The front end (#276) has to
  fetch a new one, and #267 can take the seat over, as the node now knows the account.
- Two tokens let one account in twice, until #267 decides what the second one means.
- A new hub key or node certificate means changing the other's settings. One key per node: no overlap during a change.
- Instances stay open until their owner closes them, also empty ones, and fill the nodes' limits.
- A guest can't be removed and a link can't be withdrawn except by closing the instance (#191).
- Deleting an account (#277) must close its instances on the nodes first; the database forgets them by itself.
- `protocol::VERSION` is 3.
