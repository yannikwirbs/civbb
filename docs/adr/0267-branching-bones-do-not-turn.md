# 0267: A branching bone inside a chain does not turn

Status: accepted
Date: 2026-12-28

## Context

VRChat documents "Multi-Child Type" for a chain's root only. For a bone further down with several children we turned it by the average of
them (ADR 0015 point 6). Little Blackbird's wings (#107) are chains rooted at the upper arms whose elbow has two feathers: the feathers' sag
folded the whole forearm down. Unity's image with the SDK running (`corpus/local/unity-ref/before-mask`) has the forearm where the animation
puts it, with sagging feathers.

## Decision

With `MultiChild::Ignore` a bone with several children, not counting ignored ones, does at any depth what the root does: it doesn't turn by itself, and
each child starts a chain of its own, fixed to it. It goes along with the simulated bones above it. `First` and `Average` stay as they were:
no local avatar has them with such a bone.

## Consequences

- Scored against images, not against recorded bones, since there are no new SDK recordings (ADR 0155). The numbers are in #107.
- Packages stay as they are; the solver decides.
