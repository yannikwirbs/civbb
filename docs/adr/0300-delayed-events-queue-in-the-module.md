# 0300. Delayed script events wait in a queue the module keeps

Status: accepted
Date: 2026-12-28

## Context
Worlds use `SendCustomEventDelayedSeconds`/`Frames` widely. The host has no timers, and the call needs no import.

## Decision
- The module keeps a list of heap objects (script, name, when due), held by one more root; only modules that name a `SendCustomEventDelayed*`.
- `update` runs what is due before the scripts' `Update`s, in the order sent. It takes the due ones out first, so a delay of 0 or less (or NaN) means the next update and nothing loops within one. Frames count calls of `update`.
- At most 4,096 wait; more are dropped, logged once.
- What runs is `SendCustomEvent`: the public method without parameters of that name, on an active object or not. Udon's rule for inactive objects was not checked.
- `EventTiming` is accepted and ignored: there is one update.

## Consequences
Sending walks the list, so filling it is quadratic (bounded by the cap). An object that needs LateUpdate order gets Update's.
