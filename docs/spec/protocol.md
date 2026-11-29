# CIVBB network protocol, version 1

Normative wire format between clients and nodes (ADR 0137). Where this text and `crates/protocol` disagree, the
crate decides and both are fixed.

## Transport

QUIC with ALPN `civbb`. The client opens one bidirectional stream, the **control stream**, and sends `Hello` on it
first. Control messages travel on it as frames; poses travel as QUIC datagrams, one message per datagram.

## Encoding

- Integers are little-endian: `u8`, `u16`, `u64`.
- `varint`: unsigned LEB128 of at most 32 bits in its shortest form (a longer form fails).
- `bytes(max)`: a varint length of at most `max`, then that many bytes. `str(max)`: `bytes(max)` holding UTF-8.
- A message is a `u8` tag, then the fields of its variant in the order listed. An unknown tag, a length over its
  bound, input ending early, or bytes after the message fail the message.
- A **frame** on a stream is a varint length of at most 16,384, then the message.

Every encoding is canonical: a message has exactly one byte form.

## Messages

`ClientControl` (client to node, control stream):

| Tag | Message | Fields |
| --- | --- | --- |
| 1 | `Hello` | `version: u16`, `build: str(64)` |
| 2 | `Join` | `instance: u64` |
| 3 | `Leave` | |

`ServerControl` (node to client, control stream):

| Tag | Message | Fields |
| --- | --- | --- |
| 1 | `Welcome` | `version: u16` |
| 2 | `Joined` | `instance: u64`, `you: u16` |
| 3 | `PlayerJoined` | `player: u16` |
| 4 | `PlayerLeft` | `player: u16` |
| 5 | `Refused` | `reason: Refusal` |

`Refusal`: tag 1 `Version { oldest: u16, newest: u16 }`, 2 `NoInstance`, 3 `Full`, 4 `Denied`, 5 `Protocol`.

`ClientDatagram`: tag 1 `Pose { data: bytes(1024) }`. `ServerDatagram`: tag 1 `Pose { player: u16, data:
bytes(1024) }`.

## Session

1. Client: `Hello` with its version. The tag and version bytes of `Hello` never change between versions.
2. Node: `Welcome` with the same version if it lies between the node's oldest and newest (the current and the
   previous version), else `Refused(Version)` and the connection closes.
3. Client: `Join`. Node: `Joined` with the client's player id, then `PlayerJoined` for each player already in the
   instance; or `Refused`.
4. The node announces later joins and leaves with `PlayerJoined` and `PlayerLeft`, and relays each player's `Pose`
   datagrams to the others as `ServerDatagram::Pose` with the sender's id.
5. A message that fails to decode or arrives out of order is answered with `Refused(Protocol)` and the connection
   closes.
