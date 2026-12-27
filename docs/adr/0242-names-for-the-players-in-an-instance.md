# 0242: Names for the players in an instance

Status: accepted
Date: 2026-12-27

## Context

A hub's node announces each player with its account's id (ADR 0213), and no route gave a name for an id: the voice menu listed "Player 3".
Moderators' buttons (#318) need names too.

## Decision

- `POST /v1/instances/{id}/names` takes 1 to 100 ids and answers the id and name of those that exist. For whoever may join the instance.
- The hub does not check that the ids are in the instance: it knows who is inside only roughly and late, and an id is 16 random bytes that
  one learns only in an instance with its owner, or as a friend.
- Accounts that hide are named too: who sees their body may read the name, and the answer says nothing about where or whether they are
  online. Blocks (#204) do not change this.
- The client keeps names, and that there is none, as long as the instance's world (ADR 0229), one question at a time, nothing on disk.
  After any failure it asks nothing for 30 s.

Not chosen: names from the node (it would have to be trusted with them and get them in the hub's tokens, whose format would change);
one request per id.

## Consequences

Anybody who has an account's id and may join some instance of their own can learn its name. A renamed account would show its old name until
the next join (there is no renaming today).
