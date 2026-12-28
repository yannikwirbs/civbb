# 0275: On Linux the checker keeps only the system calls it needs; larger hubs run there

Status: accepted
Date: 2026-12-28

## Context

ADR 0210's checker limits its memory, time, processes and the number of open files, and says itself that this is no sandbox
against a decoder that is taken over (#290). On Linux the limit on open files has a hole: whoever closes standard input can open
another file in its place, and a limit on processes does not hold for root. On Windows such a decoder can read files and reach the network.
A process there cannot put itself into an AppContainer once it runs; the hub would have to start it in one, with `unsafe` code for
the token, the container's profile and the handles.

## Decision

1. **Linux: a list of allowed system calls** (seccomp), set by the checker after its limits and before it reads a byte. It has what
   reading, writing, memory, locks and clocks take; every other call fails with `EPERM`: no file, socket, process, signal or
   new descriptor. A list of what is forbidden would miss each new system call. `EPERM` instead of killing the process, so that a
   call which some C library makes in passing costs a feature and not every upload.
2. **`seccompiler`** (rust-vmm, used by Firecracker) builds and installs the filter without `unsafe` code of ours. Landlock would add nothing:
   without `open` and `socket` there is nothing left for it to rule.
3. **The hub itself** gets a systemd unit, `crates/hub/civbb-hub.service`: a user of its own, its data folder as the only
   place it can write, no capabilities.
4. **Windows is ruled out for hubs that strangers can upload to.** The guide says so. The limits of ADR 0210 stay, which are enough among
   friends.

## Consequences

- Adds to point 2 of ADR 0210.
- A decoder that needs a new kind of call (threads, for example) is refused it on Linux only: the tests of uploads on CI's Linux show it.
- The list is for x86-64, 64-bit ARM and RISC-V. Elsewhere the checker refuses to work, instead of working without it.
- An AppContainer can be added when somebody has to run a larger hub on Windows.
