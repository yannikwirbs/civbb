# 0137: Protocol wire encoding, framing and version negotiation

Status: accepted
Date: 2026-11-29

## Context

M1.5 starts the network protocol (#180). The design doc fixes QUIC via `quinn` with unreliable datagrams for poses
and reliable streams for events and control (§12 Transport), a fuzzed protocol and strict server validation (§16),
and negotiated versions where servers support the current and the previous client version (§19). It does not fix
the byte encoding. `civbb-protocol` is a leaf crate: it cannot use `civbb-format`'s encodings (ADR 0098's
`Entry::encode` stays the client's; the protocol carries its bytes).

## Decision

1. **A hand-written codec, no serde.** `civbb_protocol::wire::Reader` reads little-endian fixed-width integers,
   unsigned LEB128 varints of at most 32 bits, and length-prefixed bytes and UTF-8 strings; every length is checked
   against the field's bound before its bytes are taken, so decoding allocates at most the bound. Messages are one
   tag byte followed by the variant's fields in order. Reasons: the message set is small, the bounds live at the
   read site (no separate validation step to forget), the pose message (#182) needs bit-level quantisation serde
   would not help with, and the layout is simple to write down for other implementations (`docs/spec/protocol.md`).
   No new dependency beyond `thiserror`, which the workspace already uses.
2. **Canonical encodings.** Varints must be minimal, tags known, and nothing may follow a message. So every
   message has exactly one encoding: `encode(decode(b)) == b` for every `b` that decodes, which the tests and the
   fuzz target assert. Validation (#186) can therefore compare bytes, and a relayed message is the bytes received.
3. **One enum per direction and channel.** `ClientControl` and `ServerControl` on one bidirectional control stream
   the client opens; `ClientDatagram` and `ServerDatagram` as QUIC datagrams, one message each. A client pose has no
   player id (the node knows the sender from the connection), so a client cannot speak for another player by
   construction; the node adds the id when it relays (`ServerDatagram::Pose`).
4. **Framing on streams.** Each message is prefixed by its varint length, at most `MAX_FRAME` (16 KiB). A stated
   length over the limit fails as soon as the prefix is read, so a receiver never buffers more than one frame.
   Large state (the join snapshot, #185) is sent as several messages, not one large frame.
5. **Datagram bound.** A pose payload is at most `MAX_POSE` (1,024 bytes), so a server datagram stays under QUIC's
   1,200-byte minimum datagram size whatever the path.
6. **Version negotiation.** The QUIC ALPN is `civbb` and carries no version. The first control message is
   `Hello { version, build }`; its tag and version (the first three bytes) are frozen across versions. The node
   answers `Welcome { version }` with the client's version when it lies in `OLDEST..=VERSION`, else
   `Refused(Version { oldest, newest })` and closes. Version 1 has `OLDEST == VERSION`; from version 2 on, `OLDEST`
   is the previous version. A version that changes a message keeps the old encoding in the crate and decoding takes
   the negotiated version; that machinery is added with version 2, not before.
7. **Ids.** `InstanceId(u64)`, `PlayerId(u16)` (per instance, given at join). The hub's instance identifiers (M1.7)
   map onto the 64-bit id or bump the version.

## Consequences

- Every new message needs golden bytes in `crates/protocol/tests/golden.rs`, its bounds in `docs/spec/protocol.md`,
  and a seed in `fuzz/src/bin/seeds.rs`; the `protocol_decode` fuzz target covers all four enums and framing.
- A wire change shows up as a golden-byte test failure and is a version question.
- The design doc's "protocol schema to Rust and TS" generation is not done: there is one Rust definition and a
  prose spec. Revisit when a TypeScript consumer of the protocol exists.
