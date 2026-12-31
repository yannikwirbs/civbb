# 0326: Builds run at full speed, behind the owner's programs

Status: accepted
Date: 2026-12-31

## Context

Windows 11 throttles processes without a visible window (EcoQoS): it keeps them on the four efficiency cores. Everything a session
starts is such a process. On 2026-12-31 a gate took 28 minutes instead of 2 to 6 and four tests ran into their 180 s (#393).

A process can be opted out (`SetProcessInformation`, `ProcessPowerThrottling`: control 1, state 0), by itself or by another process
of the same user, without admin rights. Children don't inherit it. Measured with busy loops on the PC under full load:

| | on efficiency cores | loops per second |
|---|---|---|
| as started | 100 % | 16 M |
| opted out | 0 % | 26 M |
| opted out, priority class "below normal" | 0 % | 7 M |

So a lower priority class does not send a process back to the efficiency cores, and it gives way to whatever runs at the normal one.

## Decision

The process that keeps the PC awake while agents work (`tools/context.py awake`, ADRs 0209 and 0254) also looks for new processes five
times a second (`tools/unthrottle.py`). For those whose program lies in the repo, its `target` folders, cargo's, rustup's or MSVC's
folder it

1. opts out of the throttling;
2. lowers the class from normal to below normal, so that the owner's game, headset runtime and client come first on every core.
   Not for `cargo.exe`, the client, the node and the hub (`civbb-client.exe`, `civbb-node.exe`, `civbb-hub.exe`): what cargo starts
   inherits the class, and `cargo run` may be the owner's. Packing (`civbb.exe`) takes minutes on all cores and goes below normal.
   A process that chose another class itself keeps it (the node's tests do).

That covers gates, plain `cargo` calls of workers and all worktrees, and nobody has to remember it. It ends as the holder does, 20 to 30
minutes after the last tool call. No system setting changes, and a process keeps nothing after its end.

Not chosen:

- `cargo xtask` with a thread or a job object: covers only what a gate starts, not the plain `cargo` calls workers mostly make, and
  needs `unsafe` for the same calls. Jobs have no documented setting for this throttling.
- A `rustc-wrapper` and a test runner in `.cargo/config.toml`: every build would depend on a program that has to be built first.
- A script that a sprint starts: ordinary sessions would forget it.
- Opting out alone: builds would then compete with the owner's game for the performance cores as equals.

## Consequences

- Adds to ADR 0209: its holder now does a second job, at about 1 % of one core each (up to three overlap).
- While the owner plays, builds get what is left and tests with real time limits may fail; that is the right way round.
- Builds still share caches, memory and the GPU with a game. For a headset session that has to be free of them: no sprint beside it.
- A gate started by hand with no session open is not covered; its terminal has a window.
- Processes that live under 0.2 s may be missed, which costs nothing.
