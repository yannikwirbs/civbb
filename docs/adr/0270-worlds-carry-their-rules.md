# 0270: Worlds carry their rules in their document

Status: accepted
Date: 2026-12-28

## Context

The client allowed flight whenever a world was loaded, because the only world was the generated test world
(ADR 0119), which had the avatar role for want of a world role (ADR 0110). Rules belong to the world's content
(#161).

## Decision

- `Role::World(World { rules: Rules { flight } })` in the document; its package kind is `ContentKind::World`.
  Every rule is a field with a default, the default allowing nothing; unknown fields are refused.
- The client takes `WorldRules` from the document (`WorldRules::of`). The generated test world says
  `flight: true`.
- `FORMAT_VERSION` stays: the role is tagged by `type`, so avatars' and items' bytes are unchanged (as for the
  optional additions of ADRs 0256 and 0264).
- Inside a hub's instance the client still switches flight off. That is the node's rule, not one for the test
  world: a node takes flying for cheating unless started with `--flight`, and nothing tells the client whether.

## Consequences

- A build from before this ADR refuses a world document; no such documents were ever handed out.
- When nodes have worlds, the instance server reads the same field and `--flight` goes.
- Poses, eye-height limits (#156) and how far voices carry become further fields with defaults.
- Loading a world from a file or a hub, the exporter and a glTF extension for worlds are not decided here.
