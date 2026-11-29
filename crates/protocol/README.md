# civbb-protocol

The network messages between clients and nodes (design doc §12; ADR 0137) and nothing else: no transport, no
engine types. Leaf crate: depends on nothing internal, so the client, the node and tools all share one definition.

- `wire`: the bounded reader and writer; every length is checked against its bound before bytes are taken.
- `message`: protocol version 1, one enum per direction and channel (`ClientControl`, `ServerControl` on the
  reliable control stream; `ClientDatagram`, `ServerDatagram` as QUIC datagrams), each with one canonical encoding.
- `pose`: the quantised avatar pose, its field-delta `Update`, and the `Sender`/`Receiver` histories that base
  updates on acknowledged states (ADR 0139).
- `frame`: length-prefixed messages on a stream, at most `MAX_FRAME` bytes each.
- `negotiate`: the version a node speaks with a client (the current and the previous one).

The wire format is specified in [`docs/spec/protocol.md`](../../docs/spec/protocol.md). Fuzzed by
`fuzz/fuzz_targets/protocol_decode.rs`.
