# 0244: Dressing another player takes that player's leave

Status: accepted
Date: 2026-12-27

## Context

ADR 0225 point 8 left dressing somebody else out, as it needs a question and an answer in the protocol and the menu. A thing on a
body covers part of what others see of a player, so nobody may put one there uninvited (design doc: safety and consent).

## Decision

- This supersedes point 8 of ADR 0225 and widens its point 5: besides what one has in a hand oneself, a player may put it on
  somebody who lets them. Without leave ADR 0225's rules stay.
- One asks, the other allows or refuses in the menu, and can withdraw at any time. Allowing needs no question first.
- **The leave lives at the node**, which is what applies requests: a client that lies gains nothing, and a withdrawal holds as soon as the
  node has it. It is told to both (wire 8) and survives a lost line with a kept seat; it ends when either leaves.
- **A refusal stays** for as long as both do, and so does a withdrawal: otherwise the question could be repeated until the other gives
  in or has to leave. The one refused is told nothing that differs from before. The other can still allow later.
- Putting on: what the dresser holds, onto a free part, nobody waiting for it, the two within reach, sitting as the item does. The wearer
  alone takes it off or dials it; the owner can put it away. A withdrawal takes nothing off: the wearer does.

Not chosen: leave kept by the clients alone (the node would have to trust the dresser); leave for all friends or kept over sessions
(needs the hub and a place to take it back); a time limit; a sound or popup for a question; adjusting what somebody else wears.

## Consequences

A new question costs a player one look at the menu per asker and stay. The node holds at most one entry per ordered pair of players in
an instance. Who refused by mistake changes it on that player's page.
