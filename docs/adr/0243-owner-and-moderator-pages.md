# 0243: The pages of an instance's owner and moderators

Status: accepted
Date: 2026-12-27

## Context

The hub and `civbb-hub-client` can kick, ban, mute, lock and name moderators (ADRs 0226, 0231, 0233); the start screen could not (#318).

## Decision

- On the page of an instance, its owner and moderators get "Lock" / "Unlock" and "People here": one list of who is there (from the
  viewer, by player number), then who moderates, is banned or muted and is not there, and a page for each with the buttons the hub would
  accept. No "are you sure": two presses lead there and each can be taken back.
- The instance as known is as old as the join, so opening its page asks the hub for it again, without anybody waiting, and after a
  refused deed too. A role that ended leads from these pages back to the instance's, with a note.
- The lists are read on opening them and after each deed; who is there is live.

Not chosen: one list per kind (more pages for short lists); refreshing by a timer; acting on somebody who is neither there nor listed;
a history.

## Consequences

A ban or mute that another moderator lifted meanwhile shows until the lists are read again. Lifting it then counts as done, though the hub
answers `not_found`: what is read right after shows how it is, a lost right too.
