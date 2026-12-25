# 0209: A process that ends by itself keeps the PC awake

Status: accepted
Date: 2026-12-25

## Context

ADR 0207's hook called `SetThreadExecutionState(ES_SYSTEM_REQUIRED)` once after a tool call, to restart Windows' idle timer. It does
not: on 2026-12-25 the PC slept at 08:54:38 in the middle of a gate, under a minute after such a call (#284). A process that held
`ES_CONTINUOUS | ES_SYSTEM_REQUIRED` kept it awake for the next 35 minutes, with the last key press nine hours ago.

## Decision

The hook starts `python tools/context.py awake`, a hidden process that holds that request for 30 minutes and ends. While the last one is
younger than 10 minutes (the age of `%TEMP%/civbb-awake`), it starts none, so at most three overlap.

ADR 0207 rejected a holder because it may outlive the work. This one does so by 30 minutes at most, and no power setting is changed.

## Consequences

- After any tool call the PC stays awake for 20 to 30 minutes. A longer wait without a call can still end in sleep.
- Sleep that the owner starts (menu, button, lid) works as always.
- The check of ADR 0207 stays: no Kernel-Power event 42 "System Idle" between the first and last tool call of a session.
