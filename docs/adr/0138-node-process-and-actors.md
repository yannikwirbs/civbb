# 0138: Node process, instance actors and backpressure

Status: accepted
Date: 2026-11-29

## Context

#181 starts `civbb-node`. The design doc fixes one Rust process (`tokio`) hosting many instances, "each an actor
pinned to one core's task queue" (§12 Instance servers), QUIC via `quinn`, and that invalid traffic is dropped,
never forwarded. It does not say how connections feed instances or what a node does with a receiver that cannot
keep up. The protocol is ADR 0137.

## Decision

1. **Tasks.** One accept loop; one task per connection (`connection::serve`) that owns the control stream's state
   (hello, join, leave in that order; anything else is `Refused(Protocol)` and the connection closes) and reads the
   connection's datagrams; one actor task per instance (`instance::run`) that owns the player list. Connection tasks
   talk to their instance through one bounded queue (1,024 events); the instance writes to players directly
   (datagrams on their `quinn::Connection`, control messages into a bounded per-player queue drained by a writer
   task).
2. **Pinning deferred.** Instances run on Tokio's multi-threaded runtime, not pinned per core. Pinning (a
   current-thread runtime per core, instances assigned round-robin) is an optimisation the load test (#190) decides;
   the actor boundary already allows it without changing the instance code.
3. **Backpressure, never unbounded buffers.**
   - Poses: a connection's pose goes to its instance with `try_send`; a full instance queue drops it. The instance
     sends relayed poses with `send_datagram`, whose bounded send buffer drops the oldest datagrams for a slow
     receiver. A pose is encoded once per sender and the same bytes go to every receiver.
   - Control: reliable messages cannot be dropped, so a player whose control queue (256 messages) is full is
     disconnected (application close code 2); its connection task then sends the leave like any other.
   - Joins and leaves are awaited into the instance queue: a leave is never lost.
4. **Player ids** are `u16` per instance, the next unused one after the last given, so an id is not reused while
   late datagrams of its previous holder may arrive. Capacity is `Config::max_players` (default 80) and is refused
   with `Refused(Full)`.
5. **Development certificates.** Each start generates a self-signed certificate for `localhost` (`rcgen`, ring
   backend like quinn's, so no cmake or nasm); the binary writes it as DER with `--cert` for clients to trust.
   Hub-issued certificates and join tokens replace this in M1.7.
6. **Instances are fixed at start** (`--instance`), until the manager's admin API creates them (#189).

## Consequences

- A slow client loses poses, not the node's memory; a client that cannot keep up even with control traffic is
  dropped. The thresholds are guesses until #190 measures.
- Validation (#186) slots into the connection task before `Event::Pose`, interest management (#188) into the
  instance's relay loop, join snapshots (#185) into its join arm.
- New dependencies: `quinn` (QUIC, design doc), `tokio` (design doc), `rcgen` (development certificates), `bytes`
  (quinn's datagram payload type, already in the tree).
