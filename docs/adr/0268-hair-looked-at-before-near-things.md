# 0268: Hair that is looked at comes before a thing that is only near

Status: accepted
Date: 2026-12-28

## Context

ADR 0266: things come before bones. At a desktop a thing is also taken without looking at it, when it lies within 2 m in front (ADR 0222), so near
any item nobody could grab the hair they looked at (#336).

## Decision

- At a desktop, in this order: a thing that is looked at, somebody else's bone that is looked at, a thing that is only near, one's own bone. In VR and in
  orbit view nothing changes.
- One's own hair comes last because it hangs before the eyes wherever one looks: it would take the key from every near thing and from others' hair.
- The ring follows: it is around a thing only while the key would take that thing.

## Consequences

- Grabbing one's own hair at a desktop needs a place without things near; in VR it doesn't.
