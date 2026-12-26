# 0237: Nothing new starts near the usage limit

Status: accepted
Date: 2026-12-26

## Context

The eleventh sprint started its last workers shortly before the owner's 5-hour limit. It stopped everybody in the middle: two finished branches
without a report, two workers that had only read. `tools/autoloop.py` checks the usage between sessions; sprints and `/continue` did not.

## Decision

- `tools/limit.py` asks for the usage (one tiny Haiku call, 3 s). From 80 % of the 5-hour limit or 95 % of the weekly one, nothing new starts.
- A PreToolUse hook on Agent refuses a `sprint-worker` then. The coordinator lets the others finish, merges, writes STATUS.md, pushes and ends.
- A `/continue` session runs it before it takes an issue, and ends if it says no.
- 80 %: that window held about $65 at list prices, an old worker cost $4.3 on average and $8.4 at most, a merge about $1.4. So a fifth is
  enough for three running workers and their merges.

## Consequences

- When the usage can't be read, work starts as before.
- What runs already isn't stopped: a session that goes on for hours after its check can still meet the limit.
- After two sprints with ADR 0236's cheaper workers the 80 % may be raised.
