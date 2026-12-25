# 0213: A player whose line was lost keeps its seat for 20 s, and a secret or its account gets it back

Status: accepted
Date: 2026-12-25

## Context

A client connects again by itself (ADR 0190), but the node gave it a new player: the others saw one leave and another join, and their
volume and mute for it were gone (#267). When only the way from the client to the node worked, it met its own old self. On a node of a
hub it did not come back at all, as its token was used up (ADR 0204), and two tokens let one account in twice. The node knows accounts
only when it belongs to a hub; friends' playtests (#202) run without one. Player numbers are known to everybody.

## Decision

1. **Every client makes a secret of 16 random bytes at its start, the seat key, and sends it with each join.** A player there that
   joined with that key is the one it gets back: number, place, avatar, and the others' settings for it. A key made by the node would
   be lost with the answer to the join, and a client that got none would then stand beside itself. The node tells the key to nobody;
   QUIC's encryption keeps it from the line.
2. **A lost line is no leave for 20 s** (`connection::GRACE`). The player stays as it stands, also for who joins meanwhile, keeps its
   place in a full instance and on a full node, and leaves then unless it is back. The client notices up to 10 s after the node,
   waits 1 to 2 s and tries for 10 s at a time, so most outages of up to about 25 s end within it.
3. **A lost line is** one that went silent, was reset, or was closed by the node as the client read too slowly. Who says it leaves,
   closes the connection itself, or breaks the protocol leaves at once.
4. **The old connection is over as soon as the new one joins,** silent or not. It hears `Refused(Elsewhere)`, and what it still says
   counts for nobody: every event of a connection carries which join it belongs to.
5. **On a node of a hub the seat is the account's.** A second token takes the player over from wherever the account was, as after a
   crash or on another PC, and its key replaces the first one's. The first client is told and stays out, or the two would take the
   player from each other for ever. Refusing the second would lock out who crashed. One account is one body per instance.
6. **There a key alone gets a seat back, without a new token,** while the seat is kept: that lets in nobody whom the hub did not let
   in for this very stay. `Join` without such a seat is `Refused(Token)`, whether there is such an instance or not.
7. **Coming back wins nothing.** Teleports left (ADR 0146) and the last place go on. A client may have walked up a stair meanwhile, so
   its first pose may be higher than ADR 0147 allows, for one teleport. A join costs its connection's rate as before (ADR 0178).
8. **Each player is announced with an identity:** the account at a hub, else half the BLAKE3 hash of its key, which does not tell the
   key and lasts while the client runs. Volume and mute are kept by it, so they hold after a restart of the node or a new number too.
   This supersedes ADR 0172's point 5 and ADR 0190's point 7 for settings; a menu page open across new numbers still sets nothing.
9. **Who has sent no pose for 1 s is shown without speed,** or it would walk on the spot for as long as it is away.
10. `protocol::VERSION` is 4: the key in `Join` and `Enter`, the identity in `PlayerJoined`, `Refusal::Elsewhere`.

Not chosen: knowing somebody again by address, avatar or place, which others can see or share; giving the seat of a lost player to
somebody who waits; a mark that somebody's line is lost.

## Consequences

- For the others a player with a dead line of 15 s stands still for those and goes on: `node/tests/seats.rs`, `client/tests/reconnect.rs`.
  Poses go on as differences to what each receiver has, and voices as after any loss.
- **Whose client crashes or loses power stands around for 30 s,** not 10. Closing the window is a leave as before.
- After a restart the node has no seats: without a hub everybody joins anew, with old settings but new numbers; with one, each client
  ends with "a new join token". The same holds after the 20 s.
- **#276 has to** fetch a token on `Refused(Token)` after a loss and join with it, keeping the link's key; stop at
  `Refused(Elsewhere)` and ask before it takes the player back; and expect account ids of others, to show names.
- #191 has to end the seat, not just the connection, when it removes somebody, and #204 can go by the identity.
- Who takes seats and vanishes blocks each for 30 s at the price of a handshake; limits per address are #262. On a node without a hub
  that was possible before by staying.
- Someone with two PCs and no hub is two people. One account in two instances of a node is still possible.
- A node learns its players' keys. A client makes a new one for every link, so no other node ever gets the same.
