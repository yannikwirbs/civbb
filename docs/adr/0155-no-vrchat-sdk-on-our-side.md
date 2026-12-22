# 0155: No VRChat SDK on our side

Status: accepted
Date: 2026-12-22

## Context

ADR 0154 paused recordings from the VRChat SDK until a legal review. This is a hobby project without a budget, and no
review is planned (#215), so the pause needs a rule that does not wait for one.

## Decision

1. The project uses the VRChat SDK as little as possible, and in the end not at all: no new recordings of its runtime,
   no reading of its internal state. New compatibility work follows VRChat's public documentation and the avatar files.
2. The exporter stops needing the SDK in the project (#217). Creators' build tools that need it (#97) run in the
   creator's own project, not in ours.
3. The existing solvers and their tests stay.
4. If a rights holder objects to a part, that part is taken down first and discussed afterwards.

## Consequences

- Supersedes ADR 0154.
- New PhysBone or contact features may match less exactly, and new Unity reference images lack moving PhysBones.
- #211 still stands: nothing opens to strangers before its list is done. Invite-only use needs none of it.
