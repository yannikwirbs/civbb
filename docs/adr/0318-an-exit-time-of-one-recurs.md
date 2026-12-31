# 0318: An exit time of exactly 1 recurs, and states that pass through a still pose are short

Status: accepted
Date: 2026-12-31

Supersedes ADR 0056, point 2, for an exit time of exactly 1.

## Context

After an emote the next one was ignored for 8 s (#367). The way back leads through two states on the SDK's standing clip, both left at
exit time 1. That clip is empty in our exports; we fill it with a breathing one of 4 s (ADR 0108). With a short clip our runtime never
left the first state: the clip ended during the fade into it, when transitions aren't asked, and we took 1 for "asked once".

Unity 6000.3 (`Goldens.Record`: clips of 0 to 1 s, exit times 0 to 3, a 0.25 s fade in, three frame times, looping or not): an exit time of 1
leaves exactly when one of 0 does, every cycle. One above 1, even 1.0001, is asked once and is missed if reached during the fade.

## Decision

1. An exit time up to and including 1 is reached once per cycle; one above 1 once.
2. On loading, a state whose own clip is a standing or sitting one that we fill, and which it leaves by an exit time of at most 1 without
   conditions, gets a still clip of 0.1 s. States that wait for a condition keep the breathing one. The creator's transitions stay as they are.

## Consequences

- The next emote starts about 0.6 s after the last one ends, standing and seated.
- 0.1 s is our choice. The clips in the SDK's files are placeholders without a length, which Unity plays as 1 s; how long VRChat's own are is
  not known here. An avatar that uses such a state as a pause gets a shorter one.
- States with an exit time of 1 and a condition that comes true later are now left at the end of the next cycle instead of never.
