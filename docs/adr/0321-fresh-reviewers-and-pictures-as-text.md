# 0321: Fresh reviewers, smaller planners, and pictures read by an agent

Status: accepted
Date: 2026-12-31

## Context

The owner's 5-hour limit filled quickly in sessions 99 to 107, and pictures were suspected. Measured from the transcripts, at list prices (a full window is worth about $60):

- Pictures cost $3.93 of $250 since 2026-12-28. Only sessions 102 and 103, with the owner's videos, had many: 63, at about 3,900 tokens each, a quarter of those sessions' cost and up
  to 43 % of their context.
- The two sprints with planners (ADR 0304) cost $93, and 18 planners $59 of it: $3.27 each, against $0.82 for a worker. A planner waits for its worker and then reviews. A subagent's
  cache lives for 5 minutes, so each review began by writing 150 to 250 k tokens again.

Claude Code can give an agent a cache of one hour (`experimental: cacheTtl: 1h` in its file), whose writes cost 1.6 times as much. All 21 planners replayed with their real calls and
pauses, in dollars: as it was 62; one-hour cache 54; a fresh reviewer that reads 30 to 60 k tokens again 48 to 53; both together 62.

## Decision

1. A planner ends with its brief. A new agent, `sprint-reviewer`, reviews the branch from the brief and the diff.
2. No one-hour cache: with 1 nobody waits, and it would only make the writes dearer.
3. A planner reads in steps, about 100 KB in its first call, and aims to end under 150 k tokens. At the hook's note (120 k) it writes the brief with what it has.
4. An agent idle for over 5 minutes gets no message but a worker its defects; otherwise a new one starts from the files.
5. A video, or more than two pictures, is looked at by the agent `picture-reader` (Sonnet), which answers in text. A session itself opens nothing over 1600 x 900, and asks the state log
   first.
6. `tools/session-stats.py` takes a cache read as 0.05 of the input price, not 0.1: only then do the prices fitted to Claude Code's own totals come out round.

## Consequences

- The reviewer hasn't seen the planning. It reads some code again, and it may question the brief, which put in three of the five defects of session 100. If reviews get worse, go back to
  planners that review, with the one-hour cache: that saves 14 % of their cost instead of 16 to 23 %.
- `picture-reader` can misjudge clipping and poses; it names the crop to look at. Recording the desk's input (#390) should make most videos unnecessary.
- No local vision model for now: the best large models find 78 % of glitches in game videos and are weak at clipping and body poses (VideoGameQA-Bench, arXiv 2505.15952), which are
  our bugs. To be looked at again after #390.
- Checked after the next sprint with `tools/session-stats.py`: planners and reviewers together under $2.60 per issue, no planner over 150 k tokens.
- Supersedes ADR 0304 for who reviews.
