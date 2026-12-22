# 0154: No new recordings from the VRChat SDK until the legal review

Status: superseded by 0155
Date: 2026-12-22

## Context

Design doc §20 leaves open how far working with VRChat SDK component data is allowed and asks for a legal review. It was
scheduled before the public beta (#211). Compatibility tests recorded from the SDK's runtime (ADRs 0046, 0047, 0049) are
older than that review, and more would be recorded in M1.8.

## Decision

1. The review moves from Phase 4 to now (#215, needs-user), and covers the recordings as well as the exporter.
2. Until it is answered, no session records new behaviour from the SDK's runtime or reads its internal state. Existing
   tests stay as they are; work that needs a new recording waits or follows VRChat's public documentation.
3. Unity's own behaviour (ADR 0013) is not affected.

## Consequences

- #77 and #92 may have to wait or be built from the documentation.
- The answer gets an ADR that replaces this one.
