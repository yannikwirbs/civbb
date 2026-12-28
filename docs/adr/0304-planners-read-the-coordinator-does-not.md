# 0304: Planners read for a sprint, the coordinator does not

Status: accepted
Date: 2026-12-28

## Context

ADR 0236 has the sprint's coordinator read the code of every issue and write the briefs. Every later call pays for that again. Session 99 reached 250 k tokens after two small fixes, three
briefs for running workers and one spare, before any worker had reported: it began at 36 k, and of 400,000 characters of tool results nearly all large ones were code read
for briefs (`python tools/context_use.py <transcript>`). Lessons in `LESSONS-sprint.md` since session 70 say "read less"; that did not help, because the command asked for the reading.

## Decision

- An agent `sprint-planner` per issue reads, decides the design and writes the brief to `scratch/<N>/`. It reports in 12 lines. It also reviews the worker's branch, as it still has the code in its context.
- The coordinator opens no source files and no diffs. It chooses issues, starts planners and workers, merges, and writes the docs. Its own small fixes go to a worker too.
- Two planners may run beside three workers, as they build nothing.
- Checked by `tools/context_use.py` at the end of each sprint; the number goes into `SESSIONS.md`.

## Consequences

- Code is read twice, by planner and worker, but each in a context that ends with the issue.
- The coordinator can't notice a bad design itself; it relies on the planner's report and review and on the gate.
- Not yet tried. If a sprint still ends at the limit with fewer than five issues' work merged, the table of the script says why. Supersedes ADR 0236 for who reads and briefs.
