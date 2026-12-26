# 0236: The coordinator reads and briefs, workers build on a cheaper model, and a stuck agent is replaced

Status: accepted
Date: 2026-12-26

## Context

The owner wants the agent loop's time and tokens cut tenfold, the coordinator to be the one who reads, and an agent that gets nowhere to be
replaced after two or three tries. Measured on the last four sprints (transcripts, 24 workers, list prices): a worker costs $4.3 on average, the
coordinator $1.4 per issue. A worker's cost is a third each re-reading its context, reading for the first time, and output. It reads 94 k
tokens of code and 24 k of docs, is at 60 k to 350 k tokens before its first edit, and spends a quarter of its cost until then. Three or more red
cargo runs in a row happened to 3 of the 24, so tries that lead nowhere are not the main cost. The eleventh sprint ended when the
usage limit stopped everybody at once.

## Decision

1. **The coordinator reads** the issue, docs and code, decides the design and writes a brief with places, signatures, traps and tests
   (`sprint.md`, step 3). Workers don't read `docs/ai` or explore; they name what the brief lacked.
2. **Workers run on Sonnet at medium effort**, half Opus' price per token. The gate and the coordinator's reading of the diff stay as they are.
3. **Three tries at one problem**, then the agent stops and hands off: the error, the tries, what is ruled out, the best guess. In a
   sprint a fresh worker goes on in the same worktree on Opus; in a normal session a fresh session does, from a comment on the issue and a local
   `wip/<N>` branch. A second handoff parks the issue.
4. **`tools/context.py` reminds**: subagents too, once past 120 k tokens of context, and everybody after three red cargo runs in a row. It can't tell
   whether they failed on the same problem, and doesn't see runs in the background, so the agent decides. `maxTurns: 60` ends a worker that ignores both.
5. **A worker gates once**, at the end, not before each commit. `main` is gated at every merge as before.

## Consequences

- Expected, not measured: about $2.5 per issue instead of $5.7. Tenfold is out of reach this way: the coordinator's own share is already more
  than a tenth. The next step would be to weaken the gate or the reading of diffs, which we don't do.
- More rests on the brief: a wrong one costs a worker. Sonnet's quality on this code is unknown.
- Check after two sprints with `tools/session-stats.py`: cost per issue, context at a worker's first edit (under 50 k), handoffs, defects found when merging,
  red gates on `main`. If more than one issue in four is handed off or sent back, set `model: opus` in `sprint-worker.md` and keep the rest.
- Supersedes 0160's silent hook in subagents and workers' own reading, and 0206's point 6 on model and effort; adds to 0092.
