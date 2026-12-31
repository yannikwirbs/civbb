# 0327: A world's script may be late now and then

Status: accepted
Date: 2026-12-31

## Context

ADR 0278 point 5 gives a call into a world's module 20 ms of wall time and stops the module for good when it takes longer. A PC that is
loaded or slow holds an honest call up for that long: seen on GitHub's runner (#386), and possible in play, where all scripts of the
world stay dead until it is loaded again.

Fuel bounds what a module computes. Time is there for what costs hardly any fuel: bulk instructions and long host calls. A world's
scripts run on a thread of their own (ADR 0281), so a late call holds up no frame, only the scripts.

## Decision

The 20 ms hold on average, not for each call. `Limits::slack` (1 s) is what calls may be late altogether: a call that takes longer than
`update_time` uses it up by the difference; an `update` that takes less gives back what it left. The epoch deadline of a call is `update_time`
plus the slack that is left; past it the module is stopped as before ("out of time").

It holds for `update` and for what is asked between frames (`wants`, `scripts`, `save`), which share the one slack. Instantiation and
`start` keep their 1 s without it. What is asked between frames gives nothing back: fifty quick `save`s in a turn would refill the
whole second, and a module late in every update would never be stopped.

Not chosen:

- Counting overruns in a row: needs a second, harder limit per call anyway, and a module that is late every other time never ends.
- The thread's CPU time: platform code with `unsafe`, 15.6 ms steps on Windows, and a slow core still counts against the module.
- Only a longer limit for the first calls: a hold-up can come at any time.

## Consequences

- Replaces the time for an update in ADR 0278 point 5 and its consequence that a stall of 20 ms stops a module.
- A module that never returns and burns no fuel is stopped after about 1 s instead of 20 ms. A module may keep its own thread busy for
  up to 1 s at a time, on average no more than before.
- One held up for more than a second in all, without quick updates between to make up for it, is still stopped.
- Driven runs (ADR 0312) stay without a time limit.
