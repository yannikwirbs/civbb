# 0298: A world's scripts between players

Status: accepted
Date: 2026-12-28

## Context

ADRs 0295 and 0297 say what a script module and its host tell each other about players, owners, synced fields and network events. Between
clients nothing is sent yet (#346). A node knows no world: the client brings it, so the node can't know its objects, its scripts or which are
synced. States and names come from other players and are hostile until read.

## Decision

- **The node keeps a table, and runs nothing.** Owners by object, and the newest state by object and script, as bytes it doesn't read. Object is
  the index of the node in the world's document, script the number of ADR 0297.
- **Who shares it**: a client says `World` with the BLAKE3 hash of its script module once that is loaded. The first in an instance decides which
  module it is, until nobody with it is left; then the table is empty again. The answer to another hash is `World` without `shared`: those scripts
  run alone, as without a node. Object numbers are part of the module, so the hash vouches for both.
- **The master** is who said `World` first of those still there. The node says so, in its answer and at each change. A seat that is kept keeps it.
- **Owning**: anybody may give any object to anybody who shares the world, as in Udon. What the node hears last counts, and it tells everybody, who asked
  too. When an owner leaves, its objects are the master's; every client works that out from `PlayerLeft`.
- **States**: only the owner's count. From anybody else the node drops them and tells that client the owner and the state it has. The object in
  a state is the sender's word: a receiver ignores a state or call whose script isn't on that object in its own module.
- **How states travel**: on the control stream, continuous ones too. The node marks what changed per receiver and tells it every 50 ms, how it is by
  then, at most 8 KiB each time and only while less than half of the receiver's queue waits. A slow receiver misses states in between, never the last.
- **Who comes later** gets all owners, then `World`, then the states in the same way. Its scripts start at `World`, so `Start` knows the
  master and the owners, and `OnDeserialization` follows. A client waits 5 s for the answer and then runs them alone.
- **Calls** (network events) go to everybody else who shares the world or to the owner, at once and in order; they are not kept. Who sent it isn't told.
- **Limits**: 4,096 owners and 4,096 states an instance, 1 MiB of states together, 8,192 bytes each; past that, new ones are dropped. A client: 32 KiB of states a
  second (128 KiB at once), 50 owners and calls together a second (100 at once), 1 `World` a second (5 at once). Clients keep to half of it and put
  what waits together, so only a hostile one loses anything.
- **Players apart** (ADR 0245) still share the world, or it would fall in two. The node doesn't name one to the other: such a master or owner is
  number 65,535, "somebody". Calls and states name nobody anyway.
- A continuous script is saved five times a second by its owner's client, a manual one when it asks; bytes equal to the last sent are not sent.

## Consequences

- Who is in a world can spoil its state, as in Udon; a kick ends that, and the table lasts only as long as the people. A hostile client can fill it with
  states of scripts there are not, which keeps new ones out until all have left. If that happens, the hub should hand nodes the world's list of synced scripts.
- An owner somebody is apart from shows as the master there; what that one then writes to the object, the node corrects.
- Not built: interpolation of continuous fields, who called, a clock that all scripts share (`Networking.GetServerTimeInSeconds`), states that outlast the instance.
- Protocol 10.
