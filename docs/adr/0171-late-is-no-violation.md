# 0171: Late is no violation, and a stalled line does not silence a client

Status: accepted
Date: 2026-12-23

## Context

A line that stalled for 1.3 s ended a talking client's connection (#236), and there is no reconnect (#203). Two causes:

- **Held packets** arrive all at once. Those over 1 s old were `Range` drops, which are strikes (ADR 0146 point 5, ADR 0159
  point 7); the 21st ends the connection.
- **Lost packets** stay unacknowledged and fill the client's congestion window (Cubic, 14 KB at first; two packets after a
  stall, and it does not grow again as the client sends so little). Then QUIC sends only probes, at intervals that double: after
  4 s of loss nothing was sent for almost 4 s more, although the line worked. The datagrams that had queued up meanwhile went
  out with the first acknowledgement, too old, and were strikes as above.

## Decision

1. **A pose or voice frame more than 1 s behind the node's clock is dropped as `Stale`, without a strike.** One more than 1 s
   ahead stays `Range` and a strike: nothing on the way makes a packet early. This supersedes ADR 0146 point 5 and ADR 0159
   point 7 for late times only.
2. **Late ones count against the rates** like any other, and before their time is looked at. Late packets are therefore no
   cheaper way to flood than packets over the rate, which never were strikes. What a line held for 4 s uses up the burst; the
   live frames after it still pass.
3. **The client's congestion window is a constant 256 KiB** (`net::link::Steady`): what it sends in 10 s in a full instance
   (about 20 kB/s of voice, poses and acknowledgements), after which the node gives a silent client up anyway. What the client
   sends is limited by its frames, not by the window, so there is nothing for congestion control to slow down but speech.

## Consequences

- `crates/client/tests/stall.rs`: lines that hold or lose everything for 1.3, 2 and 4 s, and one that stalls three times. The
  talker is heard again 20 to 60 ms after the line works, also with eight copies of the test at once.
- After a line held packets for 1 to 2 s, listeners may hear a scrap of the old words before the live ones.
- A client that sends more to the node than now (files, video) needs a real congestion controller for that.
- The other direction is unchanged: the node sends far more, so its window has to follow the line, and someone whose line lost
  everything for seconds hears and sees the others again only after the node's next probe (#240).
