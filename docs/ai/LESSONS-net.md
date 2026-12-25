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
