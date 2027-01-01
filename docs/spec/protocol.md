# CIVBB network protocol, version 11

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
- `flag`: a `u8`, 0 or 1; anything else fails the message.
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
| 7 | `Thing` | `request: Request`, see Things |
| 8 | `Grab` | `request: GrabRequest`, see Grabbing |
| 9 | `World` | `module`: 32 bytes, see Scripts |
| 10 | `Script` | `request: ScriptRequest`, see Scripts |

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
| 8 | `Items` | `host: flag`, `items`: varint count (at most 64) of (`package`: 32 bytes, `name: str(64)`), see Things |
| 9 | `Things` | `things`: varint count (at most 64) of `Thing`, see Things |
| 10 | `ThingsGone` | `things`: varint count (at most 64) of `thing: u16` |
| 11 | `Muted` | `muted: flag`, see Muting |
| 12 | `Dressing` | `who: u16`, `asks: flag`, `lets: flag`, `may: flag`, see Dressing another |
| 13 | `Grabbed` | `by: u16`, `hand: flag`, `hold`, see Grabbing |
| 14 | `LetGo` | `by: u16`, `hand: flag`, `pose: flag`, see Grabbing |
| 15 | `World` | `shared: flag`, `master: u16`, see Scripts |
| 16 | `Owners` | `owners`: varint count (at most 2,048) of `owner`, see Scripts |
| 17 | `States` | `states`: varint count (at most 256) of `state`, whose bytes, each with 12 more, are at most 16,000 together, see Scripts |
| 18 | `Called` | `of: script`, `name: str(256)`, see Scripts |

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
full or gone. When the hub has an account removed (ADR 0223), tokens for it that expire up to 60 s after that count no more: those signed
before. Every other token, and a `Join` that gets no seat back (see Seats), is answered with `Refused(Token)` and the connection closes.
A node without a hub answers `Enter` with `Refused(Denied)` and closes. Clients read nothing of a token but its instance.

## Seats

`key` is random and secret: a client makes one and sends it with every join (ADR 0213). A `Join` whose key a player in the instance
joined with, and an `Enter` whose account has a player there, gets that player back: `Joined` names its number, the join snapshot
follows, and nobody else is told. The connection that had the player is sent `Refused(Elsewhere)` and closes; after an `Enter` only
the new key counts. Both sides begin their pose updates anew, from full states; to the other players the node goes on with its own.
A player whose connection was silent for 10 s, or closed by the node for not reading, keeps its seat for 20 s more, standing still, and
leaves then. A client that sends `Leave`, closes the connection or breaks the protocol leaves at once. So does one whose account the hub
has removed, whatever its connection does: it is sent `Refused(Token)`, and the seat is gone.

`who` says who a player is whatever its number: its account on a node of a hub, else the first 16 bytes of the BLAKE3 hash of its key.

## Muting

A hub can have an account's voice passed on to nobody in an instance (ADR 0233). The node then drops every `Voice` of that player on
arrival, whatever its client does. The client is told with `Muted`: right after `Joined` if it is so, and at every change. A client that
has just joined is not muted until it is told so. The others are told nothing. A muted client should send no `Voice`.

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
| 19 | aside | `i16`, π / 32768 radians per step: the head's turn to the left for a view turned from a held body (ADR 0333) |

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

## Things

A node may offer **items** (ADR 0217), which players spawn as **things**. `Items` lists them once after a join, each by the BLAKE3
hash of its package's manifest (as avatars) and by the name its host gave it; requests and things name an item by its index there. `host`
is whether the client may clear all things. A node without items sends no `Items`. How a client gets the packages is its own matter; it
shows something in the place of one it lacks.

- `Thing`: `id: u16`, `item: u8`, `owner: u16`, then the spot: tag 1 `Lying { place }`, tag 2 `Held { by: u16, grip, waits: flag,
  who: u16 if waits is 1 }`, tag 3 `Worn { by: u16, part, adjust }`. `by`, `owner` and `who` are players.
- `place`: 3 x `i32`, world metres x 1024, then a rotation `u32` (see Pose updates).
- `grip`: `hand: flag` (0 left, 1 right), then a point (3 x `i16`, metres x 2048) and a rotation `u32`: where the thing's origin is
  in the frame of the holder's wrist. That frame has its origin at the hand bone and the axes of OpenXR's hand joints (ADR 0144): -Z
  from the wrist to the fingers, +Y out of the back of the hand, +X to the right as seen on the back of the hand with the fingers
  pointing away. Both hands have the same axes, not mirrored ones. The lengths are metres in the world, whatever the avatar's scale. A
  held thing is drawn from the holder's pose; nothing is sent while it is held.

- `part` (ADR 0225): `u8`, 1 head, 2 face, 3 back, 4 left hand, 5 right hand, 6 hips. `adjust`: 7 x `i8`, how the wearer moved the thing
  from where its item belongs on that part: to the wearer's left, up and to the front in 1/256 of the part's width (on a hand: up is out of its
  back and the front is to the fingers), the turn about the part's point as a rotation vector along these three axes in 1/128 of 45 degrees,
  and the size, x 2^(n / 128). Every value is
  valid, so nothing moves a thing further than that. Where the part is on an avatar, how wide it is and how the item fits it are the
  client's to know, from the two packages; it is not checked that the item is made for the part. A worn thing is drawn from the wearer's
  pose; nothing is sent while it is worn.

`Request`:

| Tag | Request | Fields | Refused unless |
| --- | --- | --- | --- |
| 1 | `Spawn` | `item: u8`, `place` | there is such an item; the player owns fewer than 8 things and there are fewer than 64; it may put something there |
| 2 | `Take` | `thing: u16`, `grip` | the thing is in reach and not worn by another, the hand holds nothing else, the offset is no longer than the reach |
| 3 | `PutDown` | `thing: u16`, `place` | the player holds or wears it and may put something there, or waits for it |
| 4 | `PutAway` | `thing: u16` | the player owns, holds or wears it |
| 5 | `Clear` | | the player is the host |
| 6 | `Wear` | `thing: u16`, `part`, `adjust` | the player holds or wears it, and wears nothing else on that part |
| 7 | `AskToDress` | `who: u16` | `who` is another player who is there, and was neither asked, nor refused or allowed this |
| 8 | `MayDress` | `who: u16`, `may: flag` | `who` is another player who is there |
| 9 | `Dress` | `thing: u16`, `who: u16`, `part` | `who` lets the player; it holds the thing and nobody waits; `who` wears nothing on that part; one of the two reaches the other |

- `Take` of a lying thing puts it into the hand; of one's own, changes the grip or the hand; of one that another holds, makes the player
  the one who waits, unless somebody else in reach does already. A hand holds one thing or waits for one: a `Take` ends what the
  hand waited for.
- `Wear` puts on what the player has in a hand, and whoever waited for it waits no more; of what it wears already, changes the part or
  how it sits. Only `Dress` puts something on another, and nobody takes it off them; the owner of a worn thing can only put it away. A hand of the wearer
  takes it off by `Take`.
- `Dress` puts what the player holds onto `who`, sitting as the item does (an `adjust` of all zeros). From then on it is worn by `who`
  like anything it put on itself.
- `PutDown` by the holder gives the thing to who waits, if they are still in reach of each other, else lays it at `place`, which the
  client finds on the ground below. By who waits, it ends the waiting; `place` means nothing then.
- **Reach** is 6 m from the root of the player's newest pose to the thing, x eye height / 1.6 m for eye heights of 1.6 to 5 m. For a thing in
  somebody's hand the holder's root counts, and the longer reach of the two. Something may be put down in reach or below that, down to
  1,000 m under the root. Who has sent no pose has every request refused.
- The node tells every player what changed with `Things` (new ones too) and `ThingsGone`, at most every 50 ms and before a `PlayerLeft`: how
  each thing is by then, not what happened in between. So a client may hear that a thing is gone of which it never heard. A refused
  request changes nothing; if it named a thing, the client alone is told of its state, and of all that is about to be told. A client shows what the node says, not what it asked for. The node takes 10 requests at
  once and 4 a second after; those past that are dropped without an answer, so a client that lets go and still holds the thing a
  second later asks again.
- When a player leaves, what it holds goes to who waits or lies where it stood, as what it wears does; then its own things go, but those
  that others hold or wear become theirs. This is told before `PlayerLeft`. Things of a player whose seat is kept (see Seats) stay as they are.
- The host is who connects from a loopback address.

### Dressing another

Nobody puts anything on another player without that player's leave (ADR 0244). `AskToDress` asks for it, and `MayDress` gives or refuses
it, asked or not, and withdraws it. A refusal and a withdrawal stay while both players do: asking again reaches nobody. What was put on
before a withdrawal stays. `Dressing` says all there is between the receiver and `who`: `asks` is that `who` asks to dress the receiver
and has no answer, `lets` that `who` lets the receiver dress it, `may` that the receiver lets `who`. The node sends it to both when any of it
changes, and after a join for every player with whom one of the three holds (a kept seat knows it again). Leave ends when either player
leaves; `PlayerLeft` says so, not `Dressing`. A refused `Dress` is answered like any refused request.

## Grabbing

A hand may hold a bone of an avatar's hair, tail or skirt (ADR 0266). `hold`: `on: u16` (whose avatar, one's own included), `chain: u16`
(its place in the package's `dynamics.chains`), `bone: u16` (its place among the chain's particles, the root is 0). `hand`: 0 left, 1 right.

`GrabRequest`: tag 1 `Grab { hand: flag, hold }`, tag 2 `LetGo { hand: flag, pose: flag }`, tag 3 `ShakeOff { by: u16, hand: flag }`.

- `Grab` ends what the hand held. It is refused unless `on` is there, no other hand holds the chain, and the roots of the two newest poses
  are in reach of each other, as with things. The answer to a refused one is `LetGo` for the asking hand, to the client alone.
- `LetGo` with `pose` leaves the chain in its shape where its avatar allows posing, until somebody grabs it again.
- `ShakeOff` ends the hold of `by`'s hand if that is on the client's own avatar. A client sends it for whom its user doesn't let touch it.
- The node tells everybody, the asking client too, with `Grabbed` and `LetGo`, at once. The node doesn't know avatars: a client ignores a hold whose
  chain or bone the avatar lacks, or that its avatar doesn't allow.
- What is sent is only who holds what. Every client simulates the chain itself and pulls the bone to the palm of the holder as it shows it.
- When a player names another avatar, holds on it end: `LetGo` is told before `Avatar`. When a player leaves, its holds and those on it end with
  `PlayerLeft`; no `LetGo` is told. Players apart hear of no hold that one of them has part in, and becoming apart ends holds between the two. When a hand goes on to a
  bone that somebody may not hear of, that one is told `LetGo` for what it held.
- The join snapshot has a `Grabbed` for every hold, after the players. Shapes left by `pose` are not in it.
- A `Grab` past 10 at once and 4 a second is dropped without an answer; `LetGo` and `ShakeOff` count too, in a budget of their own of the same size.

## Scripts

Players whose worlds run the same script module share its objects' owners, its scripts' states and their calls (ADR 0298). The node keeps
the table and doesn't know the module.

- `script`: `object: varint` (the index of the world's node that the script is on), `script: varint` (its number in the module, ADR 0297). `owner`:
  `object: varint`, `player: u16`. `state`: `of: script`, `bytes(8192)`, which only the module understands.
- `ScriptRequest`: tag 1 `State { state }`, tag 2 `Own { owner }`, tag 3 `Call { of: script, to: u8 (1 others, 2 owner), name: str(256) }`.
- `World` of a client names its module by the BLAKE3 hash of its bytes: after every `Joined`, once the module is loaded. The first in the instance decides
  which one is shared until nobody who shares it is left; then nothing of the table stays. The node answers with `Owners`, as many as it takes, then
  `World`, then `States`. Without `shared` the client gets nothing more, and what it asks for is dropped, as is what a client asks for that sent no `World`.
- A client whose scripts share nothing names 32 zero bytes instead (ADR 0313). That hash is never the shared one and is answered without `shared`; the node only
  notes that this player runs scripts, which lets floors carry players up (ADR 0309). A player whose module is refused
  because another one is shared counts as running scripts too.
- The master is who shared the world first of those still there, and owns what is in no `Owners`. `World` is sent again when it changes. When a player leaves
  or names another module, its objects are the master's, and all are told so in `Owners`.
- `Own` gives an object, whoever has it, to a player who shares the world. All who share it are told, who asked too. If the player doesn't share it, or
  the table is full (4,096 objects), nothing changes and who asked is told the owner.
- `State` counts from the owner of its object, if the table has room (4,096 states, 1 MiB together): the others are told. Anybody else is told the owner, and the
  state if there is one. A receiver ignores a state or call of a script that its module doesn't have on that object.
- Owners, a new master and states are told at most every 50 ms, how they are by then, owners first; states at most 8 KiB each time (one longer than what is
  left waits, but one always goes) and only while less than half of the client's queue is full.
- `Call` is passed on at once: to `others`, or to the owner by the node's table, who may be the caller. It isn't kept.
- A player that the receiver is apart from (see Session) is 65,535 in `World` and `Owners`. States and calls of such a player are passed on.
- A client may send 32 KiB of states a second (each counted with 12 bytes more) and 128 KiB at once, 50 `Own` and `Call` together a second and 100 at once,
  1 `World` a second and 5 at once. What is past that is dropped without an answer.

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
   `Refused(Denied)`, and the client may ask again (ADR 0178). After the players come `Items`, if the node offers any, and `Things` with
   all there are, if there are any (see Things); a client that joined before forgets the things it knew.
5. The node announces later joins (without a pose) and leaves with `PlayerJoined` and `PlayerLeft`, and relays each
   player's poses to the others as `ServerDatagram::Pose` with the sender's id (see Pose updates).
   A node of a hub keeps two players apart while the account of one has blocked the other's (ADR 0245): neither is told of the other's
   joining, avatar or leaving, or is sent its poses or voice. A block during a stay shows as `PlayerLeft`, its end as `PlayerJoined` with avatar
   and pose, as in the join snapshot. What the other holds, wears or, lying there, owns is `ThingsGone`, as is the answer to a request about it.
6. After the join a client sends `ClientControl::Avatar` whenever it names or changes its avatar; the node keeps
   the newest and announces it to the others as `ServerControl::Avatar`.
7. When an instance is closed, its players are sent `Refused(Closed)` and the connection closes.
8. A message that fails to decode or arrives out of order is answered with `Refused(Protocol)` and the connection
   closes.
9. A client reads its control stream: the node closes the connection when a message waits 10 s for room on it, or when 512
   messages wait (code 2).
