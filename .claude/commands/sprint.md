---
description: Coordinate parallel workers on independent issues (ADR 0160); /continue is the normal session
---

Run a sprint as its coordinator (ADRs 0160, 0206, 0236). The owner asks for subagents by starting this command. Arguments, if any,
name the issues or the number of workers: $ARGUMENTS

You are the one who knows the code. You read once, for all issues of the sprint; workers get what they need from you and don't explore.

1. **Start** as CLAUDE.md says (STATUS.md, LESSONS.md, `tools/ci.sh`), and read `docs/ai/LESSONS-sprint.md`. `main` must be clean, green and pushed: worktrees
   start from it. Look for finished work first: `git log --oneline main..sprint/<name>` for each worktree. Check free disk space
   (`df -h /d /g`); each worktree needs its own `target`.
2. **Pick** issues: STATUS.md's Next first, then the milestone, then the next milestones. Prefer issues in areas you have read already.
   Two run at once only if neither needs the other and they work mainly in different crates. Not for workers: `needs-user`, load tests, parity,
   benchmarks, and changes of a few dozen lines, which you make yourself once you have read the place. Three workers at most. Start one
   after the other: the next once the one before has its first build behind it. An issue too big for one brief is split first.
3. **Read, then brief.** For each issue read the issue, its STATE.md section, its topic lessons, the ADRs it builds on and the code it
   changes (CODEMAP.md, then by range, several in one call). Make the design decisions. `tools/slot.sh <name>` (ADR 0164; `--merged` only
   when you have seen that `main` has the work: it throws the branch's commits away) prints the path of a worktree on `main` with built
   dependencies. Then an Agent call, `subagent_type: sprint-worker`, no `isolation`. The brief, 150 lines at most:
   - worktree, issue, its ADR number (next free), what the others change at the same time;
   - **Goal** and "done when", as tests by name and what each shows;
   - **Design**: what you decided and why, limits, what not to build;
   - **Places**: `file:line` with the function and what changes there, the signatures and types it needs, an existing piece to copy from;
   - **Traps**: the lines of the lessons and ADRs that apply, copied, not named; files near 1,000 lines;
   - the STATE.md section to update, and the commands that test it.
   A hook refuses a worker when the usage limit is nearly full (ADR 0237): then go to step 8. Before reading for a new issue, ask `python tools/limit.py`.
4. **While they run**, don't edit code in their crates and don't poll. Choose the next issue and write its prompt; do small independent work.
5. **A report arrives: refill first.** If an issue is ready that doesn't need the finished one, start its worker at once in a spare
   warm worktree on the current `main`, and only then merge. An issue that needs the finished one waits for its merge.
6. **Merge** each branch alone: read the report and `git diff main...sprint/<name>`, write its lines for the lessons and
   `docs/adr/README.md`, then in the background `tools/merge.sh <name> "docs: ..."` (cherry-pick, code map, gate, push). When it can
   change what is drawn: `--no-push`, then `tools/parity.sh`, compare every view, then `git push`. A red gate never gets pushed. Fix a
   defect yourself if it is small; send a real one back with SendMessage, once. "What the brief lacked" goes into the next brief.
   **A HANDOFF, a partial result (out of turns) or a second defect: that worker is done.** Don't resume it. Check its best guess
   against the code you know, then start a fresh worker in the same worktree with `model: "opus"`, the old brief corrected and the handoff. If
   that one hands off too, stop: put both handoffs into a comment on the issue, keep the work (`git switch -c wip/<N>` in the worktree, commit), and take
   another issue.
7. **Keep** its worktree: its `target` serves a later issue. Remove one only for disk space: first the link
   (`cmd //c rmdir <its target>`), then `git worktree remove`, its branch and its folder beside `main`'s real `target`.
8. **End** when the owner says so, nothing suitable is left, or the context hook reports. Let running workers finish and
   merge them, run the measurements that waited, then CLAUDE.md's end-of-session steps. Tell the owner what was closed,
   what is unfinished and what to try by hand. Last of all, after the push, send a
   `PushNotification` (load it with ToolSearch): issues closed, what is unfinished, what the owner has to do. Send one earlier only
   if the whole sprint is stuck on the owner. It reaches the phone only while Remote Control is connected (`/remote-control`).
