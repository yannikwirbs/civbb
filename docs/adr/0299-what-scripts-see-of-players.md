# 0299: What scripts see of players

Status: accepted
Date: 2026-12-28

## Context

ADR 0295 fixed what a module can ask about players; the client has to fill it in (#346).

## Decision

- Numbers are `PlayerId + 1`, alone 1. The master is the lowest number there, until the node names one.
- No frame and no time before the join is complete and, after it, every name is known or 3 s have passed; scripts'
  `Start` runs knowing who is there. Later only somebody new is left out while their name is waited for (3 s), never the master.
- Places: root, eyes, hands (+Z to the fingers, +Y out of the back; not checked against VRChat), play space, humanoid
  bones under Unity's numbers. Heads and roots have +Z ahead. None without a posed island.
- A script's speeds are held to 0..20 m/s and gravity 0..10, and no jump or rise goes past 0.9 m at scale 1: the node
  takes 0.459 + 0.3 step + 0.5 slack = 1.259 m for flying (`validate::Climb`), and a jump may end on a step.
- What a world leaves unset stays ours (jump 3 m/s, not ADR 0295's 0). Stopped scripts give the speeds back.

## Consequences

A world that sets a higher jump than 0.9 m jumps lower here. With no node to be reached, the scripts wait until the
connection ends for good.
