# 0309: Where a world's scripts run, the node lets players be carried up

Status: accepted
Date: 2026-12-29

## Context

Where flight is off the node drops poses that rise straight up by more than a jump and a step (ADR 0147). Since ADRs 0285 and 0307 scripts
move floors and seats, so somebody on a lift stands still for the others until they come down (#363). The node holds no world and doesn't
know which floors move. It does know whether players of an instance run a script module: their clients name it (ADR 0298).

The check was never tight: 45° at any speed passes, circling or shaking counts as a way walked, and a jump of any height costs one teleport
(three, then one per 2 s, ADR 0146). It stops the plain cases, not somebody who writes a client to get around it.

## Decision

- **A rate, only where scripts run.** While a player of the instance has named a script module, a player may rise 5 m/s
  (`validate::RIDE`) on top of what walking and a jump allow. Common lifts do 1 to 3 m/s. The allowance is not saved up: standing still for
  a minute gives nothing.
- **A faster rise takes a teleport there** instead of being dropped, as after a silence (#292). It costs what a jump to that place costs
  already, so it allows nothing new, and a fast lift is shown in hops of 2 s at worst instead of not at all.
- **Without scripts nothing changes**: nothing can carry a player there.
- **The client names its module even if none of its scripts share anything**: a lift need not be synced. The message exists, so neither
  the wire nor its version changes.

Not chosen: a world that says it has moving floors (format, exporter, hub and node would have to carry a word that a client can claim as
easily as a module), and lifts told by the scripts' owner (much traffic, and just as easy to claim).

## Consequences

- In a world with scripts, or by claiming one, a changed client can rise straight up at 5 m/s. It could rise faster before, at a slant.
- Sitting down on a seat over 1.3 m up (ADR 0147) works at once in such worlds, for a teleport.
- A rider of a lift over 5 m/s has fewer teleports left for a moment; a respawn then shows up to 2 s late.
- To revisit when the node knows the world's colliders.
