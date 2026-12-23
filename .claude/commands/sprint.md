---
description: Coordinate parallel workers on independent issues (ADR 0160); /continue is the normal session
---

Run a sprint as its coordinator (ADR 0160). The owner asks for subagents by starting this command. Arguments, if any,
name the issues or the number of workers: $ARGUMENTS

1. **Start** as CLAUDE.md says (STATUS.md, LESSONS.md, `tools/ci.sh`). `main` must be clean, green and pushed: worktrees
   start from it. Check free disk space (`df -h /d`); each worktree needs its own `target`.
2. **Pick** issues: STATUS.md's Next first, then the milestone, then the next milestones. Two run at once only if neither
   needs the other and they work mainly in different crates. Not for workers: `needs-user`, load tests, parity, benchmarks.
   Two workers; a third once the first `target` folders are measured and at least 15 GB would stay free. Start one
   after the other: the next once the one before has its first build behind it.
3. **Send** each: `tools/slot.sh slot-a` (then `slot-b`, `slot-c`; ADR 0164) prints the path of a worktree on `main` with
   built dependencies. Then an Agent call: `subagent_type: general-purpose`, no `isolation`. The prompt holds that path
   as the only place to work (`cd` there first, absolute paths into it for file tools), the issue number, its
   ADR number (next free, one per worker), what other workers are changing, anything STATUS.md says about the issue, and:
   "You are a sprint worker: follow 'Sprint workers' in CLAUDE.md."
4. **While they run**, don't edit code in their crates and don't poll. Prepare the next issue or do small independent work.
5. **Merge** each finished worker alone: read its report and `git diff main...<branch>`, then
   `git cherry-pick main..<branch>` in the main checkout. On a `CODEMAP.md` conflict regenerate it. Then
   `cargo xtask codemap && cargo fmt --all && cargo xtask ci`, fix, push. Send real defects back to the worker with
   SendMessage. A red gate never gets pushed.
6. **Write** what the worker reported into STATE.md, the lessons and `docs/adr/README.md`. Keep its worktree: its
   `target` serves the next issue. Remove one only for disk space: first the link
   (`cmd //c rmdir <its target>`), then `git worktree remove`, its branch and its folder beside `main`'s real `target`.
7. **Next**: give the free slot the next suitable issue; issues that waited for this one are now possible.
8. **End** when the owner says so, nothing suitable is left, or the context hook reports. Let running workers finish and
   merge them, run the measurements that waited, then CLAUDE.md's end-of-session steps. Tell the owner what was closed,
   what is unfinished and what to try by hand.
