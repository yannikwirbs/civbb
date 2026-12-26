# civbb-protocol

The network messages between clients and nodes (design doc §12; ADR 0137) and nothing else: no transport, no
engine types. Leaf crate: depends on nothing internal, so the client, the node and tools all share one definition.

- `wire`: the bounded reader and writer; every length is checked against its bound before bytes are taken.
- `message`: one enum per direction and channel (`ClientControl`, `ServerControl` on the
  reliable control stream; `ClientDatagram`, `ServerDatagram` as QUIC datagrams), each with one canonical encoding.
- `pose`: the quantised avatar pose, its field-delta `Update`, and the `Sender`/`Receiver` histories that base
  updates on acknowledged states (ADR 0139).
- `thing`: the toy box: items, things, who holds them and what is asked of them (ADR 0217).
- `token`: join tokens, which a hub signs and a node checks (ADR 0204); `hex`: the text form of keys and tokens.
- `frame`: length-prefixed messages on a stream, at most `MAX_FRAME` bytes each.
- `negotiate`: the version a node speaks with a client (for now only the current one, ADR 0181).

The wire format is specified in [`docs/spec/protocol.md`](../../docs/spec/protocol.md). Fuzzed by
`fuzz/fuzz_targets/protocol_decode.rs`.
