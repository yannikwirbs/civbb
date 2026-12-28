# 0289: A world says where players start

Status: accepted
Date: 2026-12-28

## Context

Players start on rings around the world's origin (ADR 0167) and who falls off comes back there (ADR 0182). A creator whose
world is built elsewhere, or faces another way, has no say (#348).

## Decision

- `World.spawn: Option<NodeIndex>`: a point on the ground; its +Z, on the ground, is where who starts there looks. Without it
  the origin. Read at rest, like stations. One is enough: the rings around it hold 80 people.
- Left out when absent, so an old world's bytes do not change and `FORMAT_VERSION` stays (as ADR 0281 did for `scripts`).
  Clients from before this refuse a world that has one (`deny_unknown_fields`).
- The rings of ADR 0167 go around the spawn, at its height, their angles counted from its yaw; each place looks at the middle.
  With a spawn a place is only good if nothing is between: a ray from 1 m above the spawn to 1 m above the place hits nothing,
  so a wall or a small room does not put people outside. Without a spawn there is no such check.
- No place free: the spawn itself. It is not the first choice: players who join together don't know of each other yet, and the
  ids that spread them over a ring cannot spread them over one point.
- A player who is alone and offline stands at the spawn from the first frame.
- `civbb build --world` takes `spawn = <node name or number>`.

Not built: several spawns, a spawn radius, a script moving it.

## Consequences

Creators choose the start. In a room too small for the rings, players who join stand in one another at the spawn. A spawn
with no ground under it lets players fall and come back there again. Several spawns or a radius would be another field.
