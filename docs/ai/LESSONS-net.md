# Lessons: protocol, node, client network and audio

Read before working on the wire, the node, `net` or `civbb-audio`.

- cpal does not convert the format of captured sound on WASAPI, unlike played sound. After a lost frame Opus can bring a
  pure gliding tone back several times too loud (#231; `Speaker` guards against it, a bare `Decoder` still does it): test loudness with a voice-like buzz, latency with a glide and
  normalised correlation. Run real-time tests eight at once before trusting them.
- `Status::Joined` does not mean that poses flow: the player first gets its place, about one round trip later and only
  with an island (ADR 0167). Tests wait for `Network::sent > 0` and measure walks from the player's place, not the origin.
- A new field of the protocol's `Pose` also needs `crates/node/benches/load.rs` and `fuzz/src/bin/seeds.rs`; `cargo test` builds
  neither. The field-bit bytes pinned at the end of `protocol/tests/golden.rs` move with it (#235).
- A client that uploads sends `Expect: 100-continue`, or a refusal can be lost to a reset connection (#275).
- A test client's line is lost in 1 s by giving it `max_idle_timeout` 1 s and saying nothing: QUIC takes the lower of both sides
  (`node/tests/seats.rs`). A client that only watches for more than 10 s needs `keep_alive_interval` (#267).
- Every test client needs a `SeatKey` of its own (`client::key()`): two with the same one throw each other out (#267).
- Compare a remote player's place with where its owner is now, not with where it was shown before: it still arrives for some 100 ms (#267).
- Hub tests share one address, which gets 10 sign-ins, registrations or device codes a minute: give extra ones `.from("1.1.1.x")` (#277).
- The hub's times are whole seconds, so rows made in one test tie: don't rely on their order (#277).
- `hub/tests/node.rs` is a stand-in for a node's admin API that can be away, or run something before it opens an instance (#279).
- A node with items (`Config::items`) sends `Items` and, if there are any, `Things` after the players' snapshot: tests that count what
  comes after a join must expect them (#297).
- A test hub's folder is named by process number, and Windows gives those again: close a `rusqlite::Connection` before the `Server` is
  dropped, or the folder stays (#289, #301).
- `fetch::loader` writes to the cache after the avatar is shown: tests wait for the file (`Cache::wait` in `hub/tests/fetch.rs`, #289).
- A control queue fills only after the client's stream window (1.25 MB by default): a test of a full queue needs a client with a small
  `stream_receive_window` (#304).
- `hub/tests/removal.rs` has a real node in the hub's tests; `hub/tests/node.rs` is the stand-in (#295).
- In the hub's `tidy.rs` instances close before accounts are removed, or who was in a closing one hears `Token` instead of `Closed` (#295).
- Tests of the client library against a hub: `fetch::start()` and `fetch::device(&server, name)`, then `register`. For a hub that lies:
  `hub-client/tests/lies.rs` (#305).
- Errors of `serde_json` can quote the hub's text: show them only through `Error`'s `Display`, which cuts and cleans them (#305).
- Poses are datagrams, requests come on the control stream: under load the node may handle a pose before a request sent earlier. A test
  that needs an order asks about a thing that isn't there and waits for the answer first (#292).
- A path with `{account}` in the hub's tests needs `request.account` set, or the test sees `route` instead of `session` (#191).
- The hub's stand-in node says who is inside only when `State::who` is set; else it counts as a node from before ADR 0228 and friends are
  `unknown` (#311).
- Tests that poll the hub with a session: an account has 60 requests, then 5 a second. About 150 ms between polls, and an own `.from(...)`
  (#311).
- A request on the control stream can also overtake the first pose, and the node ignores requests of a player without one: tests wait for
  several sent poses, not for `sent > 0` (#299).
- The hub's test client checks every answer against `openapi.json`, and each schema there needs a `"type"`, also beside an `enum` (#312).
- The lying hub in `hub-client/tests/lies.rs` resets the connection on a `PUT` without a body: test refusals there with `DELETE` or `POST` (#312).
- What a hub tells a node about an instance goes into `PUT /instances/{id}` with a count of its changes: a call of its own could be answered
  "not open" while a token's request is just opening the instance with the state from before (#313).
- A node test client's control stream also holds `PlayerJoined` of whoever came later: skip those before expecting a message (`told` in
  `node/tests/muted.rs`). A node that can start anew with the same address and certificate is `Home` in `client/tests/hub.rs` (#313).
- A line of `protocol/tests/golden.rs` that was pushed is never edited, though the gate would not notice: take the next version, also while no
  zip with the last one is out (#313, ADR 0181).
- A test that opens more than 32 connections at once from 127.0.0.1, or more than one a second after that, sets `Limits::connections_per_address` (ADR 0251); otherwise
  it fails with `handshake: ConnectionClosed(CONNECTION_REFUSED)`.
- A test that makes a `Link` without a certificate gets `Event::Ended` some time later, which clears `Network::players`: wait for `Status::Ended` before adding any, as
  `with_menu` in `client/tests/voice_controls.rs` does (failed only on a busy PC, session 78).
- A test over a real node that waits to see a state that ends by itself (a hold that is shaken off) can miss it: on a slow runner its start and its end
  arrive in one step. Step only the client that has to see it until it has, then the others. A pause in `toys::until` after each step reproduces it.
- The node sends states with its 50 ms tick, except a called script's own, which goes before the call (ADR 0310) up to 8 KiB per tick: a test must not assume that other states come before a call (#357).
- A server that doesn't return a sender's own state must return it once if it told the sender another's in between, or the two stay apart (#346).
- Owner 0, which scripts see as the master, is not the node's owner: what to send or refuse is decided by `Shared::owner` (#346).
- What the client's scripts own by their own view and what `Shared::owners` lists can differ since #361 (the client skips an `Own` the node's table implies). Anything that resets owners must not rely on `Shared::owners` alone.
- A request that the server answers to its sender too needs no timer to survive a lost line: keep it until any answer about that object, and compare the new table with what was named before (`Shared::unheard`, #358).
- Dropping a state "because the bytes are equal to what was sent" is wrong when the script may have moved on: load it, and only keep the memory of what was sent (#360).
- `Link::numbering` doesn't change when a reopened instance gives a client its old number again: whatever must match the node's new table is reset at `News::fresh`, not at renumbering (#365).
- A compiled module exports `scripts` only if something in it is networked: without it `Actor::scripts()` is empty and `Wire::shares()` false, however many scripts move things. The client then names zeros (`UNSHARED_MODULE`, ADR 0313), never the real hash: the first hash named shuts out all others (#363).
- A test with several clients over a real node: each is moved to a spawn place, maybe a while after joining; wait, then `put` them. `Link::connect` joins at once, so make links in the order the players should join (#349).
