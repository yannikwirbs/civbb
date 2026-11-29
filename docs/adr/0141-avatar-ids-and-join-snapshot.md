# 0141: Avatar ids on the wire and the join snapshot

Status: accepted
Date: 2026-11-29

## Context

Design doc §12 Join flow step 4: the node sends a join snapshot of players, avatar manifests and networked object
state, so late joiners get a correct world; step 5: the client streams content from the CDN and swaps avatars in as
they arrive. #184 (remote players) needs to know which avatar each player wears, #185 asks for the snapshot and
avatar changes. Until the hub and CDN exist (M1.7) there is no manifest service: a client looks packages up by hash
in a local cache. ADRs 0137 to 0140 made the control stream carry joins and leaves only; ADR 0139 made the node
keep every player's newest pose. The order of #184 and #185 is open; #184 cannot spawn anything before this.

## Decision

1. **#185's wire part comes first**, then #184 on top of it.
2. **An avatar is named by an `AvatarId`: 32 bytes**, the BLAKE3 hash of the package's manifest (its CBOR bytes, as
   signed). The manifest lists every blob by hash, so the id pins the whole package; the protocol crate only carries
   the bytes (it depends on nothing internal). The id stands in for the "avatar manifest" of the join flow: a
   client fetches the manifest by id (M1.7) or finds the package in its cache (#184).
3. **The avatar is not part of `Join`.** A client sends `ClientControl::Avatar { avatar }` whenever it knows or
   changes its avatar (its package may still be loading at join); the node keeps the newest and announces it to
   the others as `ServerControl::Avatar { player, avatar }`. A player without one yet is shown as a placeholder.
4. **The snapshot is the existing `Joined` plus one `PlayerJoined` per player**, which now carries the player's
   avatar and newest pose, each optional (a flags byte: bit 0 avatar, bit 1 pose; other bits invalid). The pose is
   a full `Update` from the newcomer's relay sender for that player, so the newcomer applies it with its
   `pose::Receiver` and acknowledges it like a relayed datagram, and the node's later deltas build on it. Live joins
   are announced the same way, without a pose. The node queues the snapshot before it relays any datagram to the
   newcomer; a datagram that still overtakes it carries a newer sequence number, and the receiver then drops the
   snapshot's update as stale.
5. **Networked world objects (Phase 2) extend the snapshot** with further messages between `Joined` and live
   traffic; nothing here fixes their shape. The protocol version stays 1 until a release (ADR 0137).

## Consequences

- A late joiner sees still players in their current pose at once, not after their next movement.
- The snapshot costs one control message per player (at most 80 per instance, `civbb_node::MAX_PLAYERS`, within the
  256-deep control queue; about 190 bytes each with a full 10-point pose).
- The id is the manifest's hash, not the signature's: re-signing the same manifest with another key keeps the id.
  The platform key check of §15 Delivery happens when the manifest is fetched, not on the wire.
- No "snapshot complete" marker: a loading screen that waits for the snapshot (M1.7 join flow) adds one.
