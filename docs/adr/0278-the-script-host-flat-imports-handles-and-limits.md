# 0278: The script host: a flat list of imports, handles that name, and limits that stop for good

Status: accepted
Date: 2026-12-28

## Context

ADR 0276 runs the scripts of a migrated world as one Wasm module, made by our compiler from C#, and left open whether it speaks
WIT. The module is untrusted content (design doc §11 "Scripting"). Calls into the host are frequent (89 per frame in the measured
world) and carry a few floats.

## Decision

`civbb-script-host`, on wasmtime 48 (two years of fixes).

1. **A flat list of imports of a core module**, `civbb:world@0`, with number parameters and several results (vector = 3 f32,
   quaternion = 4 f32). No component model: it would return these through memory, bring its own tables and allocator calls, and
   make the compiler emit components. The table in `api.rs` is the one source; `api.txt` is written from it and the compiler
   reads that. The number is the version: 0 may still change, from 1 on an old version stays served. **This deviates** from design
   doc §11 "Host API defined in WIT", which stays for native worlds' languages, decided when they come; the functions are plain
   enough to be mirrored there.
2. **Handles are names, not possessions**: an object's number in the scene + 1, 0 is null. GameObject, Transform and the
   scripts' components on it are one handle. Nothing is counted or freed, every use is checked. Bits 20 and up are kept for a
   generation once objects can be made and destroyed. Objects are numbered in the world document's order, so the compiler writes
   references from the inspector as constants.
3. **Strings stay in the module's memory** as UTF-16, passed as address and length. Unpaired surrogates become U+FFFD.
4. **Exports**: `memory`, and `start` and `update` if wanted.
5. **Limits** (`Limits`): module 4 MiB; one memory of 16 MiB; one table of 10,000; fuel 4,000,000 per update and 200,000,000 for
   instantiation and `start`; time 20 ms and 1 s by the epoch (a thread ticking every 5 ms), for what costs hardly any fuel;
   stack 256 KiB; 64 log lines a frame of 256 units, the rest counted; names of at most 256 units.
6. **Over a limit or trapped means stopped for good.** What it changed stays. UdonSharp stops only the script that failed; that
   needs exceptions in the compiler (#340).
7. **Cache**: compiled modules in a folder, named by the module's BLAKE3, with a checksum; wasmtime refuses other versions and
   settings. It holds machine code, so only this program writes it, never anything from the network. No wasmtime `cache` feature.
8. **The scene belongs to the actor**, so host calls take no lock. Parents come before children and chains are at most 128 long.
   World values are computed level by level without matrices, as Unity does; coordinates are whatever the scene was filled
   with (converting between Unity's left-handed and ours is the client's, where it fills and reads the scene). Set values are
   read back bit for bit. Values that are not finite, and zero rotations, are ignored.
9. **Math Wasm has no instruction for** is imported in f64 from Rust's `std` (`math_sin` and others), so that rounding to f32
   gives Unity's `Mathf` results. NaN passes through, as in C#.

## Consequences

- Open: Unity normalises a rotation a script sets; the host takes it as given.
- The time limit is wall time: a module on a machine that stalls for 20 ms is stopped like one that hogs it.
- Compiling is bounded only by the module's size; a client loads off the frame thread.
- `std`'s transcendental functions may differ between platforms in the last f64 bit.
