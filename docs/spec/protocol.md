# CIVBB network protocol, version 4

Normative wire format between clients and nodes (ADR 0137). Where this text and `crates/protocol` disagree, the
crate decides and both are fixed.

## Transport

QUIC with ALPN `civbb`. The client opens one bidirectional stream, the **control stream**, and sends `Hello` on it
first. Control messages travel on it as frames; poses travel as QUIC datagrams, one message per datagram.

## Encoding

- Integers are little-endian: `u8`, `u16`, `u32`, `u64`.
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
| 2 | `Join` | `instance: u64`, `key`: 16 bytes, see Seats |
| 3 | `Leave` | |
| 4 | `Avatar` | `avatar: avatar` |
| 5 | `Ping` | `time: u64` |
| 6 | `Enter` | `token`: 152 bytes, see Join tokens, `key`: 16 bytes, see Seats |

`ServerControl` (node to client, control stream):

| Tag | Message | Fields |
| --- | --- | --- |
| 1 | `Welcome` | `version: u16` |
| 2 | `Joined` | `instance: u64`, `you: u16` |
| 3 | `PlayerJoined` | `player: u16`, `who`: 16 bytes, see Seats, `has: u8`, `avatar: avatar` if `has` bit 0, `time: u32` and `pose: Update` if `has` bit 1 |
| 4 | `PlayerLeft` | `player: u16` |
| 5 | `Refused` | `reason: Refusal` |
| 6 | `Avatar` | `player: u16`, `avatar: avatar` |
| 7 | `Pong` | `time: u64`, `server: u64` |

`avatar`: 32 bytes, the BLAKE3 hash of the avatar package's manifest (its CBOR bytes as signed; ADR 0141). `has`
bits above bit 1 fail the message.

`Refusal`: tag 1 `Version { oldest: u16, newest: u16 }`, 2 `NoInstance`, 3 `Full`, 4 `Denied`, 5 `Protocol`, 6 `Closed`,
7 `Token`, 8 `Elsewhere`.

`ClientDatagram`: tag 1 `Pose { time: u32, update: Update }`, tag 2 `Ack { acks: varint count (at most 256) of
(player: u16, seq: u16) }`, tag 3 `Voice { seq: u16, time: u32, frame: bytes(160) }`. `ServerDatagram`: tag 1 `Pose { player: u16, time: u32, update: Update }`, tag 2
`Ack { seq: u16 }`, tag 3 `Voice { player: u16, seq: u16, time: u32, frame: bytes(160) }`. An empty voice frame fails the
message.

## Join tokens

A node may belong to a hub (ADR 0204): it has the hub's public key, and lets in only who sends `Enter` with a token of that hub
instead of `Join`. A token is 152 bytes:

| Bytes | Field | |
| --- | --- | --- |
| 32 | node | the BLAKE3 hash of the node's certificate (DER) |
| 8 | run | `u64`, random, new at each start of the node |
| 8 | instance | `u64` |
| 16 | account | the account's id at the hub |
| 16 | id | random |
| 8 | expires | `u64`, the node's clock in microseconds (see Time) |
| 64 | signature | Ed25519 by the hub over the text `civbb join token v1`, a line feed, and the 88 bytes before |

The node takes a token whose signature is right (strictly, RFC 8032 without small-order keys), which names it and its run, which
expires later than now and at most 60 s from now, and whose id it has not seen. The token is used up then, even when the instance is
full or gone. Every other token, and a `Join` that gets no seat back (see Seats), is answered with `Refused(Token)` and the connection closes.
A node without a hub answers `Enter` with `Refused(Denied)` and closes. Clients read nothing of a token but its instance.

## Seats

`key` is random and secret: a client makes one and sends it with every join (ADR 0213). A `Join` whose key a player in the instance
joined with, and an `Enter` whose account has a player there, gets that player back: `Joined` names its number, the join snapshot
follows, and nobody else is told. The connection that had the player is sent `Refused(Elsewhere)` and closes; after an `Enter` only
the new key counts. Both sides begin their pose updates anew, from full states; to the other players the node goes on with its own.
A player whose connection was silent for 10 s, or closed by the node for not reading, keeps its seat for 20 s more, standing still, and
leaves then. A client that sends `Leave`, closes the connection or breaks the protocol leaves at once.

`who` says who a player is whatever its number: its account on a node of a hub, else the first 16 bytes of the BLAKE3 hash of its key.

## Time

Server time is the node's clock in microseconds since it started (ADR 0148). `Pong.server` carries it whole; a
pose's `time` is the low 32 bits of the server time at which its sender sampled it, by the sender's estimate, and
the node relays it unchanged (in the join snapshot, the newest pose's). A receiver expands it to the full server
time nearest its own estimate of now. `Ping.time` is the client's own clock, echoed in `Pong.time`. The node drops
a pose or voice frame whose `time` is more than 1 s from its clock (one ahead of it is a violation, a late one is not,
ADR 0171), and answers at most 5 pings at once and 2 per second after.

## Pose updates

`Update` (ADR 0139): `seq: u16` (wrapping), `back: u8` (the base is update `seq - back`; 0 means a full state
against the default pose), `changed: varint` (field bits, none above bit 18), `present: u16` (which optional
fields hold a value; only bits whose field is changed may be set), then each changed field in bit order:

| Bit | Field | Encoding |
| --- | --- | --- |
| 0 | root | 3 × `i32`, world metres × 1024 |
| 1 | heading | `u16`, 2π / 65536 per step |
| 2 to 8 | goals: head, left hand, right hand, hips, chest, left foot, right foot | if present: point, then rotation `u32` |
| 9 to 12 | bends: left elbow, right elbow, left knee, right knee | if present: point |
| 13, 14 | fingers: left, right | if present: 20 × `i8`, muscle × 127 |
| 15 | eyes: the user's own, while they are tracked | if present: 3 bytes, below |
| 16 | look | `i16`, π / 32768 radians per step |
| 17 | platform | 19 bytes, below |
| 18 | params | `bytes(128)`: the synced entries' codes, packed in the package's synced order |

`present` bit `i` belongs to field bit `2 + i` (goals 0 to 6, bends 7 to 10, fingers 11 and 12, eyes 13). A changed optional
field whose present bit is clear became absent. A point is 3 × `i16` in avatar space, metres × 2048. A rotation is
smallest-three: bits 30 and 31 the index of the dropped largest component of `[x, y, z, w]` (made positive), then
the other three in order, 10 bits each at bits 20, 10 and 0, as `round(c × 511√2) + 511`.

Eyes (ADR 0177): 2 × `i8`, the gaze to the left and up from the head's own direction in half degrees (the node refuses -128),
then a `u8`, how far the lids are closed (× 255; 0 where they are not tracked).

Platform: `gestures` 2 × `u8`, `gesture_weights` 2 × `u8` (× 255), `velocity` 3 × `i16` (m/s × 256), `angular_y`
`i16` (× 64), `upright` `u8` (× 255), `eye_height` `u16` (mm), `tracking`, `viseme`, `voice` (× 255) and `flags` as
`u8`s; flag bits: 1 grounded, 2 seated, 4 AFK, 8 VR, 16 mute self, 32 in station, 64 scale modified.

A receiver applies an update to its stored state `seq - back` (or the default pose when `back` is 0) and drops it
when that state is gone or `seq` is not newer than its newest; it acknowledges only updates it applied. A sender
bases updates on its newest acknowledged state still among its last 64, else sends a full state. The node applies
each client's updates, answers the newest one applied with `ServerDatagram::Ack` at its next tick, and re-encodes them
for each receiver against what that receiver acknowledged (`ClientDatagram::Ack`). A receiver is sent the newest pose
of each sender at a rate that depends on their distance (ADR 0156), so it does not see every pose.

## Voice

A `Voice` datagram (ADR 0159) holds one Opus frame of 20 ms at 48 kHz, mono; `time` is the server time of its first
sample (see Time), `seq` counts the frames the speaker sent, wrapping. A silent player sends none, so time
that passes without the count is a pause, and a gap in both is loss. The node never decodes a frame: it forwards each at
once, with the speaker's id, to the players who hear the speaker, which are those for whom it is among the 12 nearest
players talking within 25 m. Who has sent no pose has no place: nobody hears it and it hears nobody (ADR 0178).
The node accepts 55 frames a second per player, 25 at once.

## Session

1. Client: `Hello` with its version. The ALPN and the whole frames of `Hello` and `Refused(Version)` are the same in every
   version, so that two builds of any versions can tell each other apart.
2. Node: `Welcome` with the same version if it lies between the node's oldest and newest (for now both are the current
   version), else `Refused(Version)` and the connection closes.
3. Client: `Ping` (any time after the `Welcome`; the client pings once before joining, so its clock is synced, then
   once a second). Node: `Pong`.
4. Client: `Join`, or `Enter` on a node of a hub (after a lost connection `Join` there too). Node: `Joined` with the client's player id, then the join snapshot: `PlayerJoined` for each
   player already in the instance with its avatar and its newest pose, the pose as a full update numbered as the
   first of the node's relay of that player to this client (the client applies and acknowledges it like a relayed
   datagram); or `Refused`. A connection may join 3 times at once, then once per 4 s; past that the answer is
   `Refused(Denied)`, and the client may ask again (ADR 0178).
5. The node announces later joins (without a pose) and leaves with `PlayerJoined` and `PlayerLeft`, and relays each
   player's poses to the others as `ServerDatagram::Pose` with the sender's id (see Pose updates).
6. After the join a client sends `ClientControl::Avatar` whenever it names or changes its avatar; the node keeps
   the newest and announces it to the others as `ServerControl::Avatar`.
7. When an instance is closed, its players are sent `Refused(Closed)` and the connection closes.
8. A message that fails to decode or arrives out of order is answered with `Refused(Protocol)` and the connection
   closes.
9. A client reads its control stream: the node closes the connection when a message waits 10 s for room on it, or when 256
   messages wait (code 2).
