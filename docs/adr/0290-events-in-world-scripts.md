# 0290: Events in world scripts: what a player does to an object, and events by name

Status: accepted
Date: 2026-12-28

## Context

ADR 0279 runs `Start` and `Update` only. Eight of the ten UdonSharp projects (#340) react to a press or a pickup, and scripts call each
other by name with `SendCustomEvent`.

## Decision

- **One more export**, `event(event: i32, object: i32)`, there only when a script wants one. The numbers: 0 `Interact`, 1 `OnPickup`,
  2 `OnDrop`, 3 `OnPickupUseDown`, 4 `OnPickupUseUp`; new ones are added behind. The object is a handle as everywhere (ADR 0278).
- Every script on the object that has the method gets it, in the order of `world.json`, only while the object is active, and after its
  `Start`. The most derived method counts, private or not, as for `Start`.
- **The host** gets the events with the frame (`Frame::events`), runs them in order before `update` and within the same fuel and time: a
  module has no more to spend because a player presses more. Events for objects that do not exist are dropped.
- The collector runs at the end of `event` too, for the same reason as in `start` and `update` (ADR 0279): no reference is on a stack.
- **`SendCustomEvent(name)`** runs at once, inside the module, on active and inactive objects: a generated function chooses by the class
  number, then compares the name with the class's public methods without parameters. A result is dropped; a name that none has does
  nothing, as in Udon.

## Consequences

- Nothing in the client raises these events yet: pressing and holding things of a world is work of its own. It will also need to know
  which objects have an `Interact`, which the module does not say.
- Not built: the delayed forms, `SendCustomNetworkEvent` (#346), `OnEnable`, `OnDisable`, `LateUpdate`, `FixedUpdate`, and every event
  with a parameter (players, colliders). They stay errors with a place.
- Supersedes ADR 0280's "not built" for `SendCustomEvent`.
