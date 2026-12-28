# 0310: A call brings its script's state

Status: accepted
Date: 2026-12-29

## Context

The node passes network events on at once and tells states with its next 50 ms tick (ADR 0298). A script that sets synced fields, asks for
serialization and then sends an event has the event run in the others' worlds with the old values (#357). What Udon promises about this order
could not be read (its documentation refused the request); worlds that count on neither order run either way.

## Decision

- Before the node passes a call to a receiver, it tells that receiver the owner of the call's object and the state of the call's script, if they are still news for it.
  Nothing else goes early: not the object's other scripts, not the master.
- These states count towards the 8 KiB a receiver is told each time. What doesn't fit, and everything while half of the receiver's queue waits, comes with the
  ticks as before; the call itself never waits.
- No change of the protocol. This refines "calls go at once" and "tells it every 50 ms" of ADR 0298.

## Consequences

- An event finds the fields its sender had sent before it, or newer ones: several states between two frames of a receiver are still one.
- An event sent before the fields are set in the same frame also finds the new ones, as the client puts a frame's states before its calls.
- Under load the old order can show again. An event that must not be missed or misread should be a synced field.
