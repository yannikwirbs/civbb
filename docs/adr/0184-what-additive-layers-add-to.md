# 0184: What an additive layer adds to when no layer below writes the slot

Status: accepted
Date: 2026-12-24

Adds to ADR 0010 (rules 1 and 3).

## Context

Frames start from the last pose when any state has Write Defaults off (ADR 0010), so an additive layer on a slot nobody else
writes grew every frame. The review of 2026-12-23 (#252) asked for a fixed value. Unity 6000.3 does both, depending on the
layers below (golden cases `additive_*`).

## Decision

As recorded: a slot no lower layer wrote this frame starts from its default, except as far as lower override layers *of the same
controller* (layer group) hold it, each within its mask, by playing a Write Defaults off state with a motion now:

- the lowest such layer decides, by its weight (at 0.5 half of the last value stays);
- a layer in a cross-fade between Write Defaults off and on then sets it to the share of the one that has it off.

States without a motion, layers above, other controllers and the additive state's own Write Defaults hold nothing. Where a
Write Defaults off motion does hold the slot the additive layer grows without end, as in Unity.

Toggle layers do not collapse (ADR 0028) in a controller with an additive layer when some state has Write Defaults off: the
collapsed layer holds nothing.

## Consequences

- Additive layers in a controller of their own, as VRChat's Additive playable layer is, no longer drift.
- Slots that no layer writes at all still follow ADR 0010 rule 1, which the same recordings show to be too simple: #263.
