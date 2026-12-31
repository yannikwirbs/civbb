# 0313: Scripts that share nothing name no module

Status: accepted
Date: 2026-12-31

## Context

The node lets players be carried up where a client has named a script module (ADR 0309). The client names one only if the module lists its
scripts, and a compiled module does that only if something in it is networked. So in a world whose only script moves an unsynced lift the node knows of no
scripts, and who rides the lift still freezes for the others (#363).

Naming the real hash there, as ADR 0309 meant it, has a price: the first hash named in an instance decides which module is shared
(ADR 0298). A module that shares nothing could then shut out one that does, for example while two versions of a world are in one instance. Its
client would also be answered as sharing after its scripts have already run, and what they gave away would go back to the master.

## Decision

- **A client whose scripts share nothing names 32 zero bytes** (`protocol::script::UNSHARED_MODULE`) instead of the hash.
- **The node never shares that module**: it answers without `shared` and keeps the player apart from those who share the world.
- **Everybody who has named a module counts for whether scripts run**, also who was refused because the instance shares another one. Until now such a player
  stopped counting when the last who shared had left.
- **`protocol::VERSION` stays 10**: no message changes its form, and no real hash is zero. A node of an older build takes the zeros for a module like
  any other: lifts work there too, and what naming the real hash costs (see above) stays until the node is updated. A client of an older build is treated as before.

This supersedes ADR 0309's point that the client names its module even if none of its scripts share anything; the rest of 0309 holds.

Not chosen: a message or a flag of its own (a new version for one bit), and letting the compiler always list the scripts (worlds would have to be converted
again, and scripts that share nothing would wait for the node's answer before they start).

## Consequences

Lifts work in every world with scripts. The one module an instance shares is always one that shares something. A changed client can claim to run scripts, as
it could before (ADR 0309).
