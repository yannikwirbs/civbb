# 0238: Tests that wait share slots, dev builds carry small debug info, and workers have a quick gate

Status: accepted
Date: 2026-12-26

## Context

#280. The median gate of a sprint worker took 113 s, 58 of them tests and 33 building. The 1,001 tests add up to 647 s, two thirds of it in the client
and the node, which mostly wait in real time (stalls, reconnecting, voice): the CPU was 28 % busy while each of them held one of 16 slots.
A test program of the client wrote 366 MB of debug info at each link. Three workers and a merge share the PC, so CPU time counts as much as time.

## Decision

1. **Three slots per CPU thread** for the full gate outside GitHub (nextest profile `pc`): waiting tests take one, all others three. The longest start first.
   64 slots with the client's GPU tests at one slot each crashed one (access violation), so new kinds of tests take three unless listed.
2. **`debug = "line-tables-only"`** in dev builds. Backtraces keep file and line; a debugger shows no variables without `CARGO_PROFILE_DEV_DEBUG=full`.
3. **`cargo xtask ci --quick`** for sprint workers: fmt, clippy, arch, rules, code map and shaders as always, tests only of crates that differ from
   `main` and those that depend on them, without the slow ones (profile `quick`). It is not noted as passed: a push still needs the full gate.
4. `cargo xtask test` picks packages with nextest's filter instead of `-p`, which built dependencies again with other features.

| Alone on the PC | before | after |
| --- | --- | --- |
| Tests of the full gate | 50 s | 31 to 39 s |
| Full gate, nothing changed | 56 s | 38 s |
| Test build after a line in `client` | 10 to 11 s, 118 CPU-s | 6.6 s, 59 CPU-s |
| Test build after a line in `format` | 16 s, 191 CPU-s | 10 s, 107 CPU-s |
| Gate after a line in `client` | (full) 49 s, 514 CPU-s | (quick) 30 s, 220 CPU-s |
| Gate after a line in `format` | (full) 61 s, 613 CPU-s | (quick) 45 s, 397 CPU-s |

The last two rows compare the new full gate with the quick one. The full gate passed 9 of 9 times, three of them beside another build.

## Consequences

- A slow test that a worker breaks and doesn't run by name shows up when merging, not in the worktree.
- Each worktree builds everything once more (about 4 min) because the debug setting changed.
- The full gate can't get much below 35 s this way: its longest test waits 29 s, and the tests need about 400 CPU-seconds. Next would be shorter waits in tests
  (`GRACE` as a setting of the node) together with cheaper pipeline tests; neither helps alone.
- If real-time tests turn unreliable during sprints, lower the slots in `run_tests` first. Adds to 0093, 0206 and 0208 (whose 16 slots it replaces).
