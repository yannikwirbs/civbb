# 0254: The PC is kept awake from the first message on

Status: accepted
Date: 2026-12-27

## Context

ADR 0209's holder starts after a tool call. On 2026-12-27 a session began at 16:56:45, the PC went to sleep at 16:56:50 ("System Idle"),
before the first tool call was done, and the session went on at 18:07:31. A message sent from another device is no input for Windows'
idle timer, so whatever was left of its 10 minutes ran out. Such a pause also lets the prompt cache expire, and the whole context is paid for
again.

## Decision

The same hook (`tools/context.py hook`) also runs on `SessionStart` and `UserPromptSubmit`. The holder and its times stay as they are.

Not chosen: another sleep time or power plan (the owner's setting), and a holder that lives as long as the session (an open window would
keep the PC awake for days).

## Consequences

- Adds to ADR 0209. From the first message on the PC stays awake for 20 to 30 minutes after the last message or tool call.
- A PC that sleeps already is not woken by this.
- The check of ADR 0207 now begins at the first message: no Kernel-Power event 42 "System Idle" between it and the last tool call.
