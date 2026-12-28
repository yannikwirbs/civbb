# 0295: Players, owners and synced fields in world scripts

Status: accepted
Date: 2026-12-28

## Context

Nine of the ten UdonSharp projects (#340) ask who plays, own objects and keep fields in step between players. Design doc §12 keeps
Udon's model for them: an owner per object, continuous or manual sync, network events. This says what a module and its host tell each
other. What goes over the network is #346's.

## Decision

- **A player is a number** above 0, null is 0, and a player who left stays a number that is not valid. `VRCPlayerApi` compares by it.
- **The host gets the players with every frame** (`Frame::players`: number, name, local, master, in VR, places), as it gets the
  input. Who is new or gone since the last frame it finds out itself: `OnPlayerJoined`, for those already there too and after `Start`,
  and `OnPlayerLeft`, through one more export `player_event(event, player)` (0 joined, 1 left), before the frame's other events and
  within the same limits.
- **Imports**, tables behind few functions as in ADR 0291: `player_count`, `player_at` (ascending), `player_number` and
  `set_player_number`, `player_name_length` and `player_name`, `player_point` and `player_turn`, `pulse`, `owner`, `set_owner`.

  | number | of a player | set | default |
  | --- | --- | --- | --- |
  | 0 | valid | no | 0 |
  | 1 | local | no | 0 |
  | 2 | master | no | 0 |
  | 3 | in VR | no | 0 |
  | 4 | walk speed | local | 2 |
  | 5 | run speed | local | 4 |
  | 6 | strafe speed | local | 2 |
  | 7 | jump impulse | local | 0 |
  | 8 | gravity strength | local | 1 |

  Places: 0 the player, 1 head, 2 left hand, 3 right hand, 4 the play space's origin, 16 and up `HumanBodyBones` by its number. One that is
  not known is zero and unturned, as Udon has it for bones an avatar lacks.
- **Every object has an owner**, the master where nobody took it and where the owner has left. `set_owner` counts at once in the module that
  calls it and is reported once per object; what the host is told since (`Frame::owners`) wins.
- **Synced fields**: the module writes and reads them itself, as bytes only it understands. Exports: `sync(script)` (0 not synced, 1
  continuous, 2 manual), `save(script)`, which hands its bytes over through the import `state(ptr, len)`, and `load(script, len)`, which
  fetches them with `read_state(ptr)`, sets the fields (a `FieldChangeCallback` runs where the value differs) and calls `OnDeserialization`.
  `RequestSerialization` is the import `request_state(script)`. 8,192 bytes a script; bytes that do not parse change nothing.
- **Network events**: the import `send(script, target, ptr, len)` (target 0 all, 1 owner) and the export `receive(script, len)`, the name fetched
  with `read_state`. Only public methods without parameters whose name does not start with `_`, as in Udon.
- **Alone**, a client's player is number 1, local and master; nothing is sent, and `send` to all or to oneself comes back in the next frame.

## Consequences

- Two halves: players and owners first, then synced fields and network events; both work alone before #346 connects them.
- Not checked against VRChat: whether player events reach scripts on inactive objects. Here they don't, like all others.
- Not built: voice and avatar audio settings, `TeleportTo`, `Immobilize`, `SetVelocity`, player tags, `OnOwnershipRequest`, player triggers and
  collisions, `PlayerData`, network events with parameters. They stay errors with a place.
