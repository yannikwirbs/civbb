# 0206: Sprints refill before they merge, merge with one script, and never gate the same tree twice

Status: accepted
Date: 2026-12-25

## Context

An audit of the seven sprints of 2026-12-23 and 24 (their transcripts) found where time and money go: the gate's median grew from
19 s to 206 s and every issue passes at least three; a free worktree waited 8 minutes for its next worker, because the coordinator
merged first; about 9 coordinator calls per merged branch; one hanging test held a sprint up for two hours; every worker loads 25 k
tokens before its first call.

## Decision

1. **The gate knows what it passed on.** `cargo xtask ci` notes the tree of `HEAD` and the compiler in `target/gate-passed` when nothing
   was changed or untracked, before and after. The pre-push hook runs `cargo xtask pre-push`, which skips the gate only if every pushed commit has
   exactly that tree. The note is per checkout: a worktree lacks `corpus/local`, so its gate says less. What the note can't see are ignored
   files (`corpus/local`) that change between gate and push.
2. **The gate says where its time went:** fmt, clippy, build, tests, rest.
3. **Tests end:** nextest ends a test after 3 minutes and it fails. Doctests and plain `cargo test` have no limit.
4. **`tools/merge.sh`** does what is the same for each branch: cherry-pick, code map, format, gate, push. Reading the report and the diff
   stays with the coordinator, before it.
5. **Refill first:** when a report arrives, the next independent issue starts in a spare worktree before the merge.
6. **`sprint-worker`** (`.claude/agents/`) holds the workers' rules, without the skills and the Agent tool, on the session's model and effort.
   Workers edit the STATE.md section of their area; STATUS, SESSIONS, the lessons and the ADR list stay with the coordinator.

No check is weaker: the same tests, lints and rules run on every tree that is pushed.

## Consequences

- Changes 0160 (shared docs, merge steps, the agent type) and 0164 (nothing is removed; more warm worktrees are of use now); adds to 0093.
- Two workers may touch the same STATE.md section when their areas meet: a conflict for the coordinator, which `merge.sh` reports.
- A worker starts on a `main` without the branch being merged. Issues that need it must wait.
- To check in the next sprints against the audit's baseline: gap until a slot is refilled (under 2 min), coordinator calls per branch
  (5 or fewer), tokens at a worker's first call (17 k or less), gate median (60 s or less). Why the gate's build takes so long is open (#280).
