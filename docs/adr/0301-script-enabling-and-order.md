# 0301. Scripts hear of being switched on and off, and run in their order

Status: accepted
Date: 2026-12-28

## Context
Worlds define `OnEnable`, `OnDisable`, `LateUpdate`, `PostLateUpdate` and `[DefaultExecutionOrder]`; the compiler refused
them. A module has no notice from the host when an object changes.

## Decision
All inside the module, with no new import or export.
- `update` calls every `Update`, then every `LateUpdate`, then every `PostLateUpdate`, on active objects, after `Start`.
- A script is enabled while its object is active in the scene. The module keeps what each script with `OnEnable` or
  `OnDisable` was told last and compares it before the first `Start`, at the beginning of `update` and right after each
  `SetActive`, so the handler has run when `SetActive` returns. It writes before it calls.
- `DefaultExecutionOrder` orders these messages, lower first, then as in `world.json`; a class without it takes its
  nearest base's. Events of objects and players keep the order of `world.json`.
- Modules of worlds without `OnEnable` or `OnDisable` carry none of it.

## Consequences
A parent switched by something other than a script is heard of at the next `update`. Each `SetActive` asks the host once
per script with either method. `enabled` of a component, `Awake` and `OnDestroy` are still missing.
