# 0149: What one connection may make the node hold, and batched acknowledgements

Status: accepted
Date: 2026-12-22

## Context

ADR 0146 bounds what a client's messages may say. Nothing bounded what a connection may cost before or beside them:
the node used quinn's default transport (100 bidirectional and 100 one-way streams of 1.25 MB each, no limit per
connection), so a client that never joined could make it buffer about 250 MB; a connection could stay forever without
joining; and connections were not capped. The default datagram send queue of 1 MiB also holds many seconds of poses
for a receiver that cannot keep up, which then sees the past. On the other side, the client acknowledged each relayed
pose in its own datagram: 2,370 a second per client in a full instance, about 190,000 for the node.

## Decision

1. The node's transport (`connection::transport`): one bidirectional stream (the control stream), no one-way ones, 64
   KiB stream and connection windows, 64 KiB datagram queues each way (about half a second of a full instance's poses).
2. A connection that is in no instance for 5 s, before joining or after leaving, is closed (`JOIN`).
3. The node refuses connections past the capacity of its instances plus 64 spare ones, which are told it is full.
4. A client lets the node open no streams.
5. The client acknowledges every 33 ms, in one datagram, the newest update applied per player. Older ones are not
   needed: a base only ever moves forward (ADR 0139 point 4).
6. Relays share one copy of a pose (`pose::Sender::share`); 80 receivers kept 80 copies in 64-deep histories.

## Consequences

- Bases are up to one interval older, still far inside the 64 states kept.
- Per-address limits and address validation (QUIC retry) are not here; #211 reviews the node before strangers reach it.
- Voice (M1.6) shares the send queue: revisit its size, or send voice first, when it exists.
