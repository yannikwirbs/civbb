# 0308. FixedUpdate runs once a frame, and lower case ends at Armenian

Status: accepted
Date: 2026-12-29

## Context
Last gaps of the script compiler that the ten projects of `tools/script-lacks.sh` show (#353, #356, #359). `FixedUpdate`: 3 scripts, none counts on a fixed
step. `OnDestroy`: 3. `Awake`: 9, all in `MonoBehaviour`s that prepare the scene in the editor, none in an UdonSharp script. `OrdinalIgnoreCase` and `ToLower`: 14
places, all of them compare with ASCII. ADR 0302 refused `ToLower` for want of Unicode's tables.

## Decision
- `FixedUpdate` runs once in every `update`, before the delayed events and the `Update`s, on active objects, in `DefaultExecutionOrder`. `Time.fixedDeltaTime` is that
  frame's `Time.deltaTime`. Steps of 0.02 s would need a clock in the module and another `deltaTime` inside them, and after a hiccup several steps would share one frame's
  fuel, which stops a world's scripts for good. There is no physics step they would have to keep up with.
- `OnDestroy` is allowed and never called: scripts can't destroy anything, and leaving a world drops its module.
- `Awake` stays an error with a place. As far as we know Udon has no such event, so running it would do what the world never did in VRChat; not checked against VRChat.
- A cast down between arrays (`(Renderer[])components`) is an error. An array doesn't know its element type, and none of the projects does it.
- `ToLower` and `ToLowerInvariant` know the letters below U+0590 (Latin, Greek, Cyrillic, Armenian) as .NET's invariant culture does, from a table of 86 ranges in the
  modules that use it; every other character stays as it is. `ToUpper` stays refused: nobody uses it.
- Overloads with a `StringComparison`: the three `...IgnoreCase` compare the lower case of each code unit, the other three compare code units (as ADR 0302, culture or not).

## Consequences
A script that adds a constant in each `FixedUpdate` depends on the frame rate. Look at this again when there is a physics step.
Ignoring case, .NET also takes a few Greek variants and the micro sign for their letter (final and other sigma, for one); we don't. Letters from U+0590 on, such as Georgian
or full-width Latin, are only equal to themselves. This replaces the second point of ADR 0302 for `ToLower`.
