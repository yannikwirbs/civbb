# 0142: Remote players: islands driven by the network, packages found by content id

Status: accepted
Date: 2026-11-29

## Context

#184: two clients in one instance see each other's avatars move (design doc §12 Join flow step 5, State sync). ADR
0141 names avatars by content id and puts each player's avatar and newest pose in `Network::players`. There is no
CDN before M1.7, so a client can show only packages it has; impostors are later. Islands are spawned and despawned
between frames, in order (ADR 0104); a system cannot do it, since the runtime keeps the order outside the ECS
world. The jitter buffer and clock sync are #187.

## Decision

1. **A remote player is an island like the local one, `local` false**, marked with `RemotePlayer { player,
   avatar }`. `Runtime::add_remotes(library)` adds both halves: between frames (`Runtime::step`, after the schedule)
   an island is spawned per player without one, swapped when the player's avatar changes or arrives, and despawned
   when the player leaves; in `NetworkApply`, after the network system, `remote_system` drives each from its
   player's newest pose with `remote::drive`, the inverse of `net::pose::of`: origin (root, heading, scale from the
   eye height over the avatar's own), IK targets, look and fingers, platform values, and the synced parameters
   unpacked from the bit stream of `pose::pack`. Animator, IK and dynamics then run locally. No interpolation yet:
   the newest pose is applied each frame until #187.
2. **`Library` finds packages by content id**: packages shown by this client (`Library::add`, keyed by
   `Package::content`), then a loader the viewer gives it (`view --cache <dir>`: files named `<id in hex>.civpkg`,
   verified with `--key`; the viewer copies its own packages there, so viewers sharing a directory see each other's
   avatars), loaded once on the I/O pool. A loaded package whose id differs is refused.
3. **A player whose avatar is unknown, missing or not named yet shows a placeholder**, the lean corpus avatar, and
   its synced parameters are not applied (they belong to another state table); platform values and targets are.
4. **Generated corpus avatars get the id of a package holding only their document** (`package::generated_id`, the
   format version and the compiler name `civbb-corpus` in its header), so clients of one build agree on it without
   files.

## Consequences

- Two viewers with `--avatar lean`, or with file packages and one shared `--cache`, see each other.
- Remote poses arrive at 30 Hz and are shown as they come: motion steps at 30 Hz until #187 buffers and
  interpolates them.
- A remote island steps like a local one (animator, constraints, IK, dynamics), so its cost counts for the governor
  (§8) once that exists.
- The cache has no size limit, eviction or signature by a platform key: M1.7's CDN client replaces the loader.
