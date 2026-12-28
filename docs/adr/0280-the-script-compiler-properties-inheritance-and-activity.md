# 0280: The script compiler: properties, inheritance between scripts and activity

Status: accepted
Date: 2026-12-28

## Context

ADR 0279 left properties, inheritance, virtual calls, `is`/`as` and more as errors. UdonSharp worlds use them (#340).

## Decision

- A type entry is `{element size, object size, class number, n, n offsets}`. Script classes are numbered in preorder over
  their hierarchy, so "is a T" is a range check; 0 is no script. A class's fields are its base's first.
- `UdonSharpBehaviour` itself is a script type: a reference to any script.
- Virtual calls need no table, since all instances are known: the one implementation among the classes in `world.json`
  is called directly, else a function per overridden method that compares the class number of `this`.
- `is`, `as` and casts work between scripts; a bad cast traps. Of engine types they are errors: nothing says what class
  a host's number stands for. `is` takes a type or a type and a name, no other pattern.
- `[FieldChangeCallback]`: an assignment through a reference other than `this` that changes the field calls the
  property's setter, which finds the old value in the field and writes it. Writing a part of such a struct field, or
  passing it as `ref`/`out`, from outside is an error. .NET cannot do this: a test script spells it out under `MANAGED`.
- `Start` and `Update` run only on active objects, `Start` once, before the first `Update` (a byte per instance behind
  the roots). The most derived one is called, private or not. A `Start` that comes late and deactivates its own object
  does not stop the `Update` that follows it in the same frame.
- Not built: interfaces, generic classes, indirect calls, other events, `enabled`, `SendCustomEvent`.

## Consequences

ADR 0279's "not in this part" no longer holds for properties of scripts, inheritance and virtual calls,
`FieldChangeCallback` and `Update` on inactive objects; `is` and `as` are new with it.
Scripts created at run time would end the direct choice of virtual implementations.
