# 0281: World scripts in the client

Status: accepted
Date: 2026-12-28

## Context

ADR 0278 runs a world's Wasm module against a small scene. A world has to carry that module and the client has to run it
without a script being able to hold a frame up (11 ms) or the world back.

## Decision

- **Format.** `World.scripts: Option<Scripts { module: BlobId }>`, left out when absent, so packages made before keep their
  bytes and ids; no format version. The import module's name (`civbb:world@0`) carries the interface version. No sources go
  in the package: creators compile, the hub checks and signs (ADR 0152), the sandbox holds what is untrusted, and a
  package goes to every visitor.
- **Who compiles.** The creator's tool, once there is a world exporter. None yet; the test world has its module checked in.
- **A thread per world shown** (`client/src/scripts.rs`): load, instantiate, `start`, then one `update` per frame sent to
  it. The frame never waits. While one is unanswered none is sent and the time adds up, so what scripts do shows one
  frame later at the earliest. Not in the frame: compiling takes tens of ms, `start` may take 1 s, one `update` 20 ms. Not
  the I/O pool: loading avatars blocks it for seconds.
- **Scene.** One object per node, handle = index + 1. Scripts see Unity's left-handed axes: x is mirrored as the exporter
  does it, both ways. What changed is put on the island's own copy of rest pose and switches; the model is shared.
- **Trouble.** A module not loaded or stopped is one line on stderr and a note in the window's title; the world stays.
  Log lines go to stderr without control characters, at most 100 per world.

## Consequences

Scripts run on each client alone: nothing is synced, and they get no input. What a player walks on stays at rest, so a
moved or hidden mesh still collides where it was. The headset shows no note of a stopped script.
