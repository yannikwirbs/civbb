# 0164: Sprint worktrees are kept between issues, and new ones start with main's built dependencies

Status: accepted
Date: 2026-12-23

## Context

ADR 0160 gives every worker a new worktree and removes it after the merge. In the first sprint three workers built
everything from nothing at overlapping times: the first gate took about 40 minutes, nearly all of it compiling.
The limit was the disk, not the CPU: the SATA SSD with the repository was 100 % busy at about 100 MB/s while compilers
waited. The same gate took 330 and 578 s beside other builds and 73 s alone in a partly built worktree.

Cargo's ids for registry crates don't depend on the workspace path; those of our own crates do. Tested on a new
worktree with 2.6 GB copied from `main`'s `target/debug/build`: 299 of 305 dependency crates were reused. `ring` was
rebuilt with the five crates above it, because its build records `CARGO_MANIFEST_DIR`.

One `target` for all worktrees was not chosen: cargo locks it, so workers would wait for each other. Hard links instead
of copies were not chosen: a file rewritten in place would change in `main` too.

## Decision

This supersedes the removal of a worktree after its merge in ADR 0160.

- A merged worktree stays and takes the next issue on a branch reset to `main`, with its `target`. At most three.
- A new one is made by `tools/slot.sh <name>`, which copies the built dependencies from `main`'s `target`. The same
  command reuses an existing one; it refuses uncommitted changes and commits that `main` lacks.
- Build folders may live on another drive: `target` is then a junction. `tools/slot.sh` follows `main`'s. On the
  reference PC they are in `G:/civbb-target/<main or worktree>`, on an NVMe SSD; the sources stay where they are.
- Workers are started one after the other: the next once the one before has its first build behind it.

## Consequences

A worker's first build compiles our own crates only, or in a kept worktree only what changed. Kept worktrees take disk
space (12 GB or more each) and cargo never cleans them: when less than 15 GB would stay free, remove one. The gain in a
whole sprint is not measured yet; compare the first gate's time in the next one.
