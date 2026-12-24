# 0178: Joins have a rate, who does not read is disconnected, and who has no place hears nobody

Status: accepted
Date: 2026-12-24

## Context

The full review (#244) proved three things any client that can join could do:

- Leave and join in a loop. Everyone else is told of each on the reliable stream: 90,000 messages a second from one client, which
  disconnected a player who takes in 200 kB/s after 7.6 s as too slow.
- Not read the control stream. The node waited without limit to write to it, so neither the 5 s of ADR 0149 nor a refusal ended the
  connection, and the player's seat stayed taken.
- Send no pose. The node took its distance to everyone as 0, so it heard speakers anywhere, and nobody saw it.

## Decision

1. **A connection may join 3 times at once, then once per 4 s** (`validate::JOIN_BURST`, `JOINS_PER_SECOND`). Past that the join is
   answered `Refused(Denied)`, counted as `Rate`, and the connection stays. 4 s is less than the 5 s a connection may be outside
   an instance (`connection::JOIN`), so a client that asks again gets in. Only joins that succeeded count: who waits for a place in
   a full instance may keep asking, as that is told to nobody.
2. **One control message may wait 10 s for the client to make room on its stream** (`connection::UNREAD`), as long as the client may
   be silent; then the connection is closed with code 2, as for a full control queue. Writing waits only for room, not for
   acknowledgements, and CIVBB's client leaves 1.25 MB of it, so a line that stalls for seconds does not come near this.
3. **The goodbye, everything still queued and the refusal, takes 2 s at most,** and the player's seat is free before it.
4. **Who has sent no pose hears nobody.** It was not heard before either. The poses of the others are still sent to it as if it
   stood next to them: a client chooses its place by them (ADR 0167).

Not chosen: `Refused(Protocol)` for joins over the rate. A client that changes instances quickly breaks nothing.

## Consequences

- CIVBB's client joins once per connection, so it never meets the rate. If it did, it would end with "join refused: Denied". A client
  that moves between instances on one connection must wait and ask again.
- A client that loads slowly hears the others from its first pose on, which is also when they see it.
- Not bounded: connecting anew for every join. 16 connections at a time from one PC still caused 5,600 messages a second (dev build).
  That needs a limit per address, which must not hit people who share one: #262.
- A client that reads one message every few seconds keeps its connection, as any client that behaves does.
