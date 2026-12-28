# 0279: The script compiler: a .NET program, a library of our own, a copying collector

Status: accepted
Date: 2026-12-28

## Context

ADR 0276 decided that UdonSharp worlds run through a compiler of our own, C# to Wasm. This says how it is built. Design doc
§11 gives an actor 16 MiB of memory; ADR 0155 wants an unsupported thing named, not silently missing.

## Decision

- **Where it runs.** `tools/script-compiler`, a program on `net6.0` with Roslyn. Every Unity that creators use brings that runtime
  (`Editor/Data/NetCoreRuntime`, 6.0.21 in both 2022.3.22 and 6000.3.28), so the exporter can start it and a creator installs
  nothing. It also runs in tests, in CI and later on a server without Unity.
- **It never sees Unity's or VRChat's DLLs.** Scripts bind to declarations in `library/`, written from public documentation, only
  what is supported. Anything else is an error with file, line and column at its use, and one run gives all of them.
- **The library has three layers:** pure (compiled into the module), runtime (with a few intrinsics) and externs (the imports).
  `Mathf.Sin(f)` is `(float)Math.Sin((double)f)`, as in Unity.
- **A handle is the object's number,** 0 is null, the same for a GameObject, its Transform and its components:
  `gameObject.transform` compiles to a null check. There is nothing to free. Comparing references of unrelated types is an error,
  because equal numbers would say "equal" where Unity says "different".
- **Interface.** Imports only from `civbb:world@0` (`api.txt`); exports `memory`, `start`, `update`. One actor per world: `start`
  makes the instances, runs the initialisers, sets the inspector's values and calls every `Start`; `update` calls every `Update`,
  in order. The inspector's values come from `world.json` and become constants in the module: there is no layout file.
- **Memory.** An object's header is the address of its type entry (bit 0 set: a forwarding address). Arrays and strings are
  `[entry][length][data]`, scripts `[entry][object number][fields]`. Literals lie below the heap and never move. The roots are one
  word per instance. Allocation bumps a pointer. A copying collection (Cheney) runs only when `start` or `update` is about to return
  and the heap is past max(2 x live, 256 kB): then no reference is in a local or on the Wasm stack, so no stack maps, barriers or
  counts are needed. The copy goes below the heap in use if all of it fits there, else above. The maximum is 256 pages (16 MiB); what
  one call allocates past it ends the module.
- **Failure.** Null, bounds and division by zero trap after logging `File.cs:line: what`. The whole actor ends, where in Unity only
  that script would.
- **Differences from .NET:** float to int saturates (NaN gives 0); `int.MinValue % -1` is 0; aliased `ref`/`out` arguments (copied in,
  copied out); .NET 6 may round a large `ulong` to float differently; logging a null string gives an empty line.
- **Not in this part,** errors for now: `foreach`, `switch`, properties of scripts, interpolation, inheritance and virtual calls,
  `FieldChangeCallback`, floats to text, `string.Format`, Unity events other than `Start` and `Update`. `Update` also runs for
  objects that are not active.

## Consequences

- The tests compile the same sources with .NET and compare logs, scene changes and the bits of floats: .NET is the specification.
- The copy needs room: with 16 MiB only about a third is sure to be usable by data that stays. A world that keeps more may end with
  "out of memory" although it would fit. Revisit (collect into the smaller rest, or a mark-compact pass) when a real world gets there.
- Garbage of one long `Start` is not collected before it returns.
- net6.0 is out of support; move with the oldest Unity we support.
