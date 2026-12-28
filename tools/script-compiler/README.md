# script-compiler

Compiles the C# scripts of an UdonSharp world, together with the values the inspector gave them, into one core Wasm
module that `crates/script-host` runs (ADR 0276, ADR 0279, ADR 0280). A .NET program on `net6.0`: the runtime every Unity a creator
uses brings along. It never sees Unity's or VRChat's DLLs.

```
dotnet build tools/script-compiler
dotnet tools/script-compiler/bin/Debug/net6.0/script-compiler.dll world.json Scripts/ -o world.wasm
```

`world.json` lists the script instances, in the order their `Start`, `FixedUpdate`, `Update`, `LateUpdate`, `PostLateUpdate`, `OnEnable`
and `OnDisable` run unless `DefaultExecutionOrder` says otherwise (ADR 0301; only on active objects, `OnDisable` as one
stops being) and
in which those on one object get its events (`Interact`, `OnPickup` and so on, ADR 0290):

```json
{"scripts": [{"class": "Door", "object": 3, "fields": {"speed": 2.5, "other": {"script": 1}, "hinge": {"object": 4}, "names": ["a", null]}}]}
```

`object` is the number of a GameObject in the world, `script` the index of an instance in this list; structs are objects
of their fields, enums numbers, chars strings of one character. A component is its object's `{"object": n}`; a material,
mesh, texture or clip is `{"asset": n}`, numbered from 1 (ADR 0291). Errors go to stderr as `file(line,col): error: what`, all
of one run, and the exit code is 1. Fields of type `object` or `object[]` are not in it (ADR 0287).

Text (ADR 0282): floats print as Unity's Mono prints them (7 significant digits), format strings must be constant, and the
culture is the invariant one.

## Layers

- `src/`: `Check` finds what is not supported; `Compiler` binds and numbers functions; `Body`, `Expr`, `Places`, `Calls`
  `Flow` (foreach, switch,
  patterns), `Nulls` (`?.`, `??`, `??=`) and `Start` turn Roslyn's operations into the intermediate form (`Ir`); `Optimize` is one pass over it; `Wasm` writes it.
  `Text` and `Formats` make text of values;
  `Types` and `Memory` describe how values and static data lie in memory.
- `library/pure`: `Vector3`, `Quaternion`, `Mathf` and so on, in C#, compiled into the module.
- `library/runtime`: the allocator and collector, strings, numbers as text, float remainder.
- `library/extern`: `Host` declares the imports; `Engine`, `Components` and `Udon` are what scripts see of Unity and UdonSharp, written
  from public documentation, only what is supported.
- The imports with their signatures are in `crates/script-host/api.txt`, which the host writes.
- `crates/script-host/tests/data/spinner.wasm` is `tests/scripts/Spinner.cs` compiled, for the host's own test. When the compiler's output changes, a
  test here fails: run `dotnet test` once with `CIVBB_BLESS=1`. `guests.wasm` beside it is `guests.cs` there on object 1, players and
  owners in the real host; nothing compares it, so compile it anew when that interface changes.

## Tests

`dotnet test tools/script-compiler/tests` (about 15 s). `cargo xtask ci` does not run them; the workflow `script-compiler` does.
A script in `tests/scripts` (with a `.json` of the same name if it needs a world) is run by .NET and as a module in
Wasmtime; the log, every change to the scene and the scene at the end must be equal. `Refused.txt` lists what is an error.
Floats and ints as text are held to the tables `tests/scripts/*-text.txt` (how made: `tests/float-text.cs.txt`).
