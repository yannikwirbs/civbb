# 0315: "Reset avatar" gives the avatar its own size back

Status: accepted
Date: 2026-12-31

## Context

A chosen eye height (ADR 0114, ADR 0144) is kept across starts, and nothing led back to the avatar's own (#380). The owner looked
for it at "Reset avatar" (ADR 0235, point 3), which only set parameters.

## Decision

"Reset avatar" > "Yes, reset" also forgets the chosen eye height. No new control. This supersedes point 3 of ADR 0235 only.

## Consequences

- The settings' writer cannot take a key away, so the file then holds `"eye_height": 0`, which reads as no chosen height, also
  in older clients.
- The avatar's own height is used, held to the world's limits; without room to grow it grows once there is room.
- Parameters cannot be reset while keeping a chosen size; the menu's size buttons set it again.
