# 0240: Choosing the avatar

Status: accepted
Date: 2026-12-27

## Context

The start screen (ADR 0229) went into an instance in a fixed avatar. An account's uploaded packages are at the hub (#308).

## Decision

- The choice is a content id in the client's settings (`plain` for the one that comes with CIVBB).
- It is loaded by the library that also shows the other players' avatars (ADR 0210): one cache, one set of checks, one download.
- A player without a body shows the plain avatar after 10 s of loading, or at once when the chosen one fails; the choice stays.

## Consequences

- Others may see the first tenth of a second of a new avatar with the old one's parameters.
- The list is only as new as its last opening.
