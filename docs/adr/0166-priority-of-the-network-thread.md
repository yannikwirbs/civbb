# 0166: The client's network thread runs before normal threads

Status: accepted
Date: 2026-12-23

## Context

A voice frame passes two threads of the client (ADR 0161): the voice thread, in Windows' "Pro Audio" class, and the network
thread `civbb-net` (ADR 0140), which ran at normal priority. Design doc §5 Threads gives only the audio thread a priority.
With every core busy (32 busy threads on 16 logical processors, eight copies of `tests/voice.rs`, 24 runs of 6 s), the voice
thread still woke within 1.3 ms, but the network thread took frames over up to 38 ms late. 23 of 1,416 pieces of 100 ms were
damaged and the median latency rose from 65 to 111 ms in the worst run (#233). A game or a build beside the client does this.

## Decision

`civbb-net` sets itself to `THREAD_PRIORITY_HIGHEST` on Windows.

- Not the "Pro Audio" class: it helps as much, but Windows admits only 32 threads per process and 128 on the PC to it
  (measured), and what strangers send should not run in a real-time class.
- Not a thread of its own for voice: poses gain from the same priority, and it would need a second connection or a lock.
- Linux keeps its default: raising a thread there needs rights the client does not have.

## Consequences

- In the same 24 runs no piece is damaged, and the latency stays between 62 and 70 ms.
- The thread takes a core from the frame's threads while it works. It handles packets one at a time and waits in between; a
  flood of them could now hold up a frame. Measure that if a full instance (#190) ever costs it more than a few percent of a core.
