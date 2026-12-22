# 0160: Sprints: a coordinator session with parallel workers in worktrees, merged one at a time

Status: accepted
Date: 2026-12-22

## Context

One session after the other (ADR 0092) keeps `main` tested as a whole, but independent issues wait for each other. The
owner sometimes has allowance that expires and wants more issues done in the same time. ADR 0092 ruled out subagent
definitions because the helpers considered then (CI triage, search, doc upkeep) saved nothing; whole issues were not
considered.

What limits it here: nearly every session edits STATUS, STATE, SESSIONS and the code map; `corpus/local` is gitignored,
so tests on local avatars skip themselves in a worktree; the PC has 10 cores, 32 GB of RAM and little free disk, and
every worktree has its own `target`.

## Decision

This supersedes "No subagent definitions for now" in ADR 0092; the rest of it stands, and `/continue` stays the default.

- The owner starts a sprint with `/sprint` (`.claude/commands/sprint.md`). That session is the coordinator.
- A worker is a subagent in its own git worktree with one issue. Issues run at the same time only if neither needs the
  other and they work mainly in different crates. Two workers at first, three at most.
- Workers run the gate and commit to their branch. They don't push and don't edit the shared docs; they report what
  belongs there. The coordinator hands out ADR numbers.
- The coordinator brings one branch at a time onto `main` (cherry-picked, so history stays linear), regenerates the code
  map, and runs the full gate in the main checkout, where the local avatars are, before pushing.
- Load tests, parity and benchmarks run in the main checkout while no worker is active.
- `tools/context.py` stays silent in subagents: it measures the coordinator's context.

## Consequences

More issues per hour, at a probably higher cost per issue (every worker pays the start cost). Conflicts and mismatched
designs become possible; the merge gate finds what tests cover. After the first sprints compare the cost per closed issue
(`tools/session-stats.py`, if it counts subagents) and the merge trouble with `/continue`.
