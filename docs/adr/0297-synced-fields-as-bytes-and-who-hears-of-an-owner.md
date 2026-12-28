# 0297: Synced fields as bytes, and who hears of a new owner

Status: accepted
Date: 2026-12-28

## Context

ADR 0295 says that a module writes and reads its synced fields itself, and names the exports and imports for them and for network
events. Building it needs what it left open: how the host finds the scripts, what the bytes are, in which order a frame's news
arrives, and `OnOwnershipTransferred`, which seven of the scripts looked at (#340) use.

## Decision

- **Scripts are numbered** in the order of `world.json`, from 0. Exports `scripts()` (how many) and `object_of(script)` (the handle of its
  object, 0 for none) beside ADR 0295's `sync`, `save`, `load` and `receive`. A script's owner is its object's. A number that is none gives 0 or nothing.
- **The bytes** of a script are a hash of its synced fields' names and types (4 bytes), then the fields in the order they are laid out: numbers
  little endian in their own size, a struct's parts one after another, a string or an array as its length in 2 bytes, 0xFFFF for null, and its
  elements. Synced can be: bool, char, all integer types, float, enums, string, the vectors, `Quaternion`, the colours and arrays of these. `load` first checks
  all of it (the hash, every length, the exact end) and then changes something or nothing. More than 8,192 bytes are not saved: that is logged, and
  the script stays as it is for the others.
- **The mode** is the class's `UdonBehaviourSyncMode`: `Manual` is 2; `None` and `NoVariableSync` are 0 and refuse synced fields; else 1 with synced
  fields and 0 without. `UdonSyncMode.Linear` and `Smooth` are taken as `None`: smoothing between two states is not built.
- `save` calls `OnPreSerialization` first. `load` sets the fields whether the object is active or not and calls `OnDeserialization` only on an active one.
- **One more export** `owned(object, player)`: `OnOwnershipTransferred` on that object's scripts, for every change of owner, the module's own included.
- **A frame's order**: players joined and left, new owners, states, network events, the player's events, the update. All within the limits of one update.
- **Targets** of `send`: 0 all, 1 the owner, 2 the others, 3 oneself. What goes to oneself, the owner's when one is it included, the host itself brings back in
  the next frame. Alone nothing else happens. At most 256 a frame, names of at most 256 units.
- **What may be called** over the network: public methods without parameters whose name does not begin with `_`, or that carry `NetworkCallable`.

## Consequences

- A world updated while people are in it has other fields: the hash refuses the old bytes, and scripts start afresh.
- Not built: `OnPostSerialization`, `OnDeserialization` with a result, `OnOwnershipRequest`, network events with parameters, `VRCUrl`, smoothing,
  `double` (the compiler has none). They stay errors with a place.
- Whether Udon calls `OnDeserialization` on inactive objects was not checked against it.
