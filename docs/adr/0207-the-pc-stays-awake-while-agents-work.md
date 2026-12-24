# 0207: The PC stays awake while agents work

Status: accepted
Date: 2026-12-25

## Context

Windows sleeps after 10 minutes without mouse or keyboard and doesn't count a working session as use. Its System log shows the
reference PC asleep in the middle of work for over three hours on 2026-12-23 and 24. ADR 0206 took two of those times for something
else: the "hanging test" of 7,347 s (asleep 19:13 to 21:15) and a gate of 4,667 s (asleep 15:30 to 16:45). No test hung.

The time limit of ADR 0206 stays, for tests that do hang. It counts wall time, so a gate that slept may report honest tests as timed out.

## Decision

The hook that runs after most tool calls (`tools/context.py hook`), of subagents too, calls `SetThreadExecutionState(ES_SYSTEM_REQUIRED)`.
Without `ES_CONTINUOUS` that restarts the idle timer once and leaves nothing set: the PC sleeps 10 minutes after the last call.

Not chosen: another power plan or sleep time (the owner's setting), a program that holds the PC awake (it may outlive the work).

## Consequences

- A wait of more than 10 minutes without any tool call can still end in sleep. If that happens, ask the owner to raise the sleep time.
- The call succeeds; that it restarts the timer is Windows' documentation, not yet seen here. Check after the next sprint left alone for
  over 20 minutes: no Kernel-Power event 42 in the System log between its first and last tool call.
- A test that "timed out": look for that event before looking for a bug.
