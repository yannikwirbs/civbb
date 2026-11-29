# 0140: The client's network thread and its queues

Status: accepted
Date: 2026-11-29

## Context

Design doc §5 Threads gives the client one network thread ("1 + async tasks: QUIC I/O, packet decode into lock-free
queues") and puts "Network apply" second in the frame pipeline; §12 sends the owner's pose at 30 Hz over QUIC
datagrams, delta-compressed against acknowledged states (ADR 0139). ADR 0103 point 7 left the thread to M1.5. The
node (ADR 0138) is AGPL and glue, so the client cannot share its code, and it hands out development certificates
until the hub issues real ones (M1.7). #183 asks for the thread, a 30 Hz pose stream that never blocks a frame, and
disconnects and refusals reported while the player keeps running.

## Decision

1. `civbb_client::net::Link::connect` starts a thread `civbb-net` running a current-thread Tokio runtime with quinn
   (ring, as the node). It connects, says hello, joins one instance (all within 10 s) and then serves three sources
   in one `select!`: poses from the simulation, the control stream, and datagrams.
2. Two bounded Tokio queues join it to the simulation, which only `try_send`s and `try_recv`s: poses (4 deep; a full
   queue drops the pose, the next one supersedes it) and events (1,024 deep: joined, player joined or left, relayed
   pose, ended). The thread drops relayed poses when the event queue is full and waits only for joins and leaves.
3. The thread owns the protocol state: one `pose::Sender` for the player's stream, acknowledged by
   `ServerDatagram::Ack`, and a `pose::Receiver` per other player, each applied pose acknowledged at once with a
   one-entry `ClientDatagram::Ack` (batching waits for interest management, #188). Events carry full poses, so the
   simulation never sees deltas.
4. The `Network` resource (`Runtime::add_network`) holds the link, the status (joining, joined as a player, ended with
   a reason) and the other players with their newest pose. `network_system` runs in `Step::NetworkApply`, after the
   player and trackers have set this frame's targets in `PosesIn`: it applies every waiting event, then, once joined,
   sends one pose whenever 1/30 s of `Dt` has gathered (at most one per frame; a long frame makes no burst).
5. `net::pose::of` builds the wire pose from the player's island: its avatar-space IK targets, look and tracked
   fingers, the origin as root, the player's yaw as heading, `Player::platform_values` (avatar-independent, so
   avatars without those entries still send them; voice and visemes 0 until M1.6), and the owner-synced entries'
   `Entry::encode` codes packed in table order, each in its `sync_bits`, least significant bit first, cut at 128 bytes.
6. The client trusts only the certificate given (`view --connect <host:port> --cert <node.der> [--instance <id>]`,
   the file `civbb-node serve --cert` writes; IPv4 addresses first). The ten lines of `civbb_node::dev::client_config`
   are copied rather than shared. Ending the link (dropping the runtime) sends `Leave` and closes the connection.
7. `civbb-node` is a dev-dependency of the client for the loopback tests only; the client binary never links it.

## Consequences

- Measured (`tests/net.rs`, debug build, one lean island, 90 frames per second for 2 s against a loopback node): 60
  poses sent, 60 received by a second client in 2.00 s; the median frame was 0.020 to 0.022 ms with the network
  against 0.019 ms for the same runtime without it, both stepped in turn.
- Remote players (#184) read `Network::players` and unpack parameters with `Entry::decode` in the same bit order;
  the jitter buffer (#187) replaces "newest pose" with timestamped states.
- A lost connection is not retried; reconnecting belongs to the join flow (M1.7).
- The viewer shows the connection in its title and prints joins and endings; nothing in the window yet.
