---
description: Coordinate parallel workers on independent issues (ADR 0160); /continue is the normal session
---

Run a sprint as its coordinator (ADRs 0160, 0206, 0236). The owner asks for subagents by starting this command. Arguments, if any,
name the issues or the number of workers: $ARGUMENTS

You coordinate and stay small (ADR 0304): open no source files and no diffs, and keep each command's output under about 60 lines. Planners read the code,
workers change it, reviewers check it. What you need to know of an issue is in the planner's report.

1. **Start** as CLAUDE.md says (STATUS.md, LESSONS.md, `tools/ci.sh`), and read `docs/ai/LESSONS-sprint.md`. `main` must be clean, green and pushed: worktrees
   start from it. Look for finished work first: `git log --oneline main..sprint/<name>` for each worktree. Then always, before any worker starts,
   `python tools/clean.py`: it deletes old build output that a sprint cut off by the usage limit left (`G:` is the owner's games drive).
2. **Pick** issues from STATUS.md's Next, then the milestone, then the next milestones, by title. Not for workers: `needs-user`, load tests, parity and
   benchmarks. Two run at once only if neither needs the other and they work mainly in different crates. Small fixes go to a worker too, several in one brief.
3. **Plan, then start.** For each issue an Agent call, `subagent_type: sprint-planner`: the issue, its ADR number (next free), a brief that exists already, what runs beside it.
   Two planners at most at once, and keep one finished brief ahead of the workers. When it reports: `tools/slot.sh <name>` (ADR 0164; `--merged` only when you have
   seen that `main` has the work: it throws the branch's commits away) prints the path of a warm worktree on `main`. Then an Agent call, `subagent_type: sprint-worker`,
   no `isolation`, whose prompt is the brief's path, the worktree, the branch, the issue and what the others change meanwhile. Three workers at most, the next once the
   one before has its first build behind it. A hook refuses an agent when the usage limit is nearly full (ADR 0237): then go to step 8.
4. **While they run**, don't poll. An agent that has been idle for over 5 minutes has lost its cache: a SendMessage pays for its whole context again. Only a worker gets one that
   late (its defects, once); for everything else start a new agent with the paths of the files. Start the planner of the next issue if no finished brief waits.
5. **A report arrives: refill first.** If an issue is ready that doesn't need the finished one, start its worker at once in a spare
   warm worktree on the current `main`, and only then merge. An issue that needs the finished one waits for its merge.
6. **Merge** each branch alone: have it reviewed by a new agent, `subagent_type: sprint-reviewer` (the brief's path, the branch, the worker's report; ADR 0321), write its lines for the lessons and
   `docs/adr/README.md`, then in the background `tools/merge.sh <name> "docs: ..."` (cherry-pick, code map, gate, push). When it can
   change what is drawn: `--no-push`, then `tools/parity.sh`, compare every view, then `git push`. A red gate never gets pushed. Send a
   defect back to the worker with SendMessage, once; the fix is checked by a new reviewer that gets the findings and the fixing commit only. "What the brief lacked" goes into the next brief.
   **A HANDOFF, a partial result (out of turns) or a second defect: that worker is done.** Don't resume it. Have a new planner check its
   best guess and correct the brief (give it both paths), then start a fresh worker in the same worktree with `model: "opus"`, the corrected brief and the handoff. If
   that one hands off too, stop: put both handoffs into a comment on the issue, keep the work (`git switch -c wip/<N>` in the worktree, commit), and take
   another issue.
7. **Keep** its worktree: its `target` serves a later issue. Remove one only for disk space: first the link
   (`cmd //c rmdir <its target>`), then `git worktree remove`, its branch and its folder beside `main`'s real `target`.
8. **End** when the owner says so, nothing suitable is left, or the context hook reports. Let running workers finish and
   merge them, run the measurements that waited, then CLAUDE.md's end-of-session steps. Tell the owner what was closed,
   what is unfinished and what to try by hand. After the push, when no build runs any more, `python tools/clean.py` again, and tell the owner what it freed. Last of all send a
   `PushNotification` (load it with ToolSearch): issues closed, what is unfinished, what the owner has to do. Send one earlier only
   if the whole sprint is stuck on the owner. It reaches the phone only while Remote Control is connected (`/remote-control`).
