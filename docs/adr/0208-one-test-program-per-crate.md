# 0208: A crate's integration tests are one program

Status: accepted
Date: 2026-12-25

## Context

The gate had become slow (#280). Measured alone on the reference PC: 46 s on an unchanged tree, 34 to 36 s of it tests, and about 40 s more
of building after a one-line edit, wherever the edit was. That build was 123 units and 500 s of work on 16 threads: `civbb-client` and
`civbb-pipeline` had 53 test files, each linked with the whole crate into a program of its own in 5 to 10 s. The longest chain
of units that wait for each other takes about 12 s. `docs/iteration-baseline.md` had rejected merging at 44 smaller programs.

## Decision

1. In crates with many test files (`anim`, `audio`, `client`, `dynamics`, `node`, `pipeline`, `render`) `autotests = false`, and
   `tests/all.rs` names every file of `tests/` as a module. The files stay where they were. A test that needs a program of its own
   (a counting `#[global_allocator]`) gets a `[[test]]` in Cargo.toml.
2. `cargo xtask rules` fails on a file in such a `tests/` that neither names: cargo would leave it out silently.
3. The doctest run is left out while no doc comment holds a code block other than ```` ```text ````. There is none today, and cargo compiled the
   libraries once more for the empty run: 6 s on an unchanged tree, up to 18 s after an edit. A first such block brings it back.
4. nextest starts the `stall` tests first: they are the longest, and only six run at a time.

| Alone on the PC | before | after |
| --- | --- | --- |
| Test build after a line in `client` | 37.4 s (503 s of work) | 12.6 s (80 s) |
| Test build after a line in `format` | 40.6 s (570 s) | 11.8 to 17.8 s |
| Whole gate after a line in `client` | about 95 s (sum of its steps) | 53 s |
| Whole gate after a line in `format` | about 110 s (sum of its steps) | 74 s |
| Whole gate, nothing changed | 46 s | 36 to 40 s |

Not chosen: more than 16 test slots (24 save 5 s of 34, but fill the CPU, and the real-time tests would judge the overload). `rust-lld` could
not be tried, as rust-analyzer holds the macro libraries open; little linking is left.
`debug = "line-tables-only"` was not tried again.

## Consequences

- One file's tests: `cargo test -p <crate> --test all <file>::`. ADRs and issues before this one say `--test <file>`.
- nextest still runs each test in a process of its own. Plain `cargo test` runs a crate's files in one process, so tests must not
  share global state across files.
- Code in a doc comment that is only indented, without a fence, does not count as a doctest.
- An error in one test file keeps all tests of its crate from building.
- About 35 s of the gate are tests that wait in real time (voice, stalls, reconnecting); that is the floor now.
