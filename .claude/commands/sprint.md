---
description: Coordinate parallel workers on independent issues (ADR 0160); /continue is the normal session
---

Run a sprint as its coordinator (ADRs 0160, 0206). The owner asks for subagents by starting this command. Arguments, if any,
name the issues or the number of workers: $ARGUMENTS

1. **Start** as CLAUDE.md says (STATUS.md, LESSONS.md, `tools/ci.sh`), and read `docs/ai/LESSONS-sprint.md`. `main` must be clean, green and pushed: worktrees
   start from it. Check free disk space (`df -h /d /g`); each worktree needs its own `target`.
2. **Pick** issues: STATUS.md's Next first, then the milestone, then the next milestones. Two run at once only if neither
   needs the other and they work mainly in different crates. Not for workers: `needs-user`, load tests, parity, benchmarks.
   Three workers at most. Start one after the other: the next once the one before has its first build behind it.
3. **Send** each: `tools/slot.sh <name>` (ADR 0164; `--merged` after a pick that conflicted) prints the path of a worktree on `main`
   with built dependencies. Then an Agent call: `subagent_type: sprint-worker`, no `isolation`. Its rules are in
   `.claude/agents/sprint-worker.md`; the prompt holds only that path, the issue number, its ADR number (next free, one per worker), what the
   others change, and what is special about the issue (what STATUS.md says, limits, formats and versions taken).
4. **While they run**, don't edit code in their crates and don't poll. Choose the next issue and write its prompt; do small independent work.
5. **A report arrives: refill first.** If an issue is ready that doesn't need the finished one, start its worker at once in a spare
   warm worktree on the current `main`, and only then merge. An issue that needs the finished one waits for its merge.
6. **Merge** each branch alone: read the report and `git diff main...sprint/<name>`, write its lines for the lessons and
   `docs/adr/README.md`, then in the background `tools/merge.sh <name> "docs: ..."` (cherry-pick, code map, gate, push). When it can
   change what is drawn: `--no-push`, then `tools/parity.sh`, compare every view, then `git push`. A red gate never gets pushed. Send a
   real defect back with SendMessage; fix something small yourself, since a resumed worker pays for its whole context again.
7. **Keep** its worktree: its `target` serves a later issue. Remove one only for disk space: first the link
   (`cmd //c rmdir <its target>`), then `git worktree remove`, its branch and its folder beside `main`'s real `target`.
8. **End** when the owner says so, nothing suitable is left, or the context hook reports. Let running workers finish and
   merge them, run the measurements that waited, then CLAUDE.md's end-of-session steps. Tell the owner what was closed,
   what is unfinished and what to try by hand. Last of all, after the push, send a
   `PushNotification` (load it with ToolSearch): issues closed, what is unfinished, what the owner has to do. Send one earlier only
   if the whole sprint is stuck on the owner. It reaches the phone only while Remote Control is connected (`/remote-control`).
