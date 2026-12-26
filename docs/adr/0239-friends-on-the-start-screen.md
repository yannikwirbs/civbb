# 0239: Friends on the start screen

Status: accepted
Date: 2026-12-26

## Context

The hub has friendships and presence (ADRs 0201, 0228), the viewer had no way to them (#308). The start screen (ADR 0229) is the
only page the viewer has in a window and in VR.

## Decision

- Two more pages of the start screen, reached from the start page and from the page of an instance: the list, and one person. People
  are added by their name at the hub, which is also where hiding is switched. There is no search.
- "Go there" is shown only where the hub says that the account gets in, and goes straight from one instance into another.
- While the pages show, the list is asked again every 10 s; a failure says nothing. Nothing is told while playing.
- Whether the player is in an instance is told by the instance the screen holds, no longer by which page shows. A join that was
  asked counts only until the player leaves.

## Consequences

The avatar page and moderation (#318) can be shown inside an instance the same way. A friend's state is as old as the hub's last
look, a minute or so: a join may be refused, and the note says why. Notifications and invitations to a friend are still to come.
