# 0259: What the SDK holds itself, without the SDK

Status: accepted
Date: 2026-12-27

## Context

ADR 0258 reads an avatar's VRChat components without the SDK. What the SDK holds itself stayed open: references to its
`proxy_*` clips, three blend trees and three masks resolve to nothing. The SDK's files may not be read (ADR 0155).

## Decision

Clips, trees and masks:

- The rewriting adds to the package copy the assets it refers to and lacks, under `Assets/CivbbStandIns/`, with the SDK's
  guids (`Editor/SdkAssets.cs`). Guids and names come from avatar files and our own exports.
- Clips are empty. The exporter names them as it does the SDK's (ADR 0042), and `civbb-anim` fills them by name.
- Masks let through the fingers their use asks for: both hands', the left's or the right's.
- The standing, crouching and prone trees are ours, not copies: 2D directional over `VelocityX` and `VelocityZ`, placed as
  our built-in locomotion is (walk 2 m/s, run 4, crouch 1, crawl 0.5), the SDK's clip guids as children. Where the SDK
  has no clip backward, the forward one runs with time scale -1. What is needed is a tree that works, not the SDK's numbers.
- No controllers of the SDK, no clips with keys, no guids added at run time.

## Consequences

- Exports with and without the SDK differ in these three trees' children.
- A guid we don't know stays a missing motion.
- A project that imported a package gets `Assets/CivbbStandIns/`; a later import of another avatar reuses it.
