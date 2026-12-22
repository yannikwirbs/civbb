# Architecture

A short map that stays current. Detailed reasoning lives in `design-doc.md` and `adr/`; a file-level index lives in `ai/CODEMAP.md` (generated).

## Paths through the system

- **Build path:** creator source package → `pipeline` (validate, normalise, compile, optimise, measure, sign) → runtime package (signed CBOR manifest + BLAKE3-addressed blobs) → hub, which checks it, signs it and stores it. The first part runs on the creator's machine (ADR 0152).
- **Runtime paths:** client ⇄ node over QUIC (shared instance state), client → hub API (accounts, join tokens), client ← CDN (content only).

## Crates and layers

| Layer | Crates | May depend on |
| --- | --- | --- |
| Contracts | `format`, `protocol`, `wit` | nothing internal |
| Engine | `core`, `render`, `anim`, `dynamics`, `audio`, `xr`, `ui`, `script-host` | `core`, `format` |
| Glue | `client`, `node`, `pipeline` | anything except other glue; `node` never `render` |

`cargo xtask arch` enforces this. Crates are created when their first issue starts, not ahead of time. `cargo xtask rules` and clippy enforce the source guardrails (ADR 0079): `// SAFETY:` on every `unsafe` block, no file over 1,000 lines, no `unwrap()` outside tests. Shared vector, quaternion and matrix helpers live in `core::math`.

## Runtime shape

`pipeline` imports glTF, VRM and Unity exports, compiles them to `format` types and writes runtime packages. `anim` and `dynamics` are pure step functions over per-avatar data. `client` holds a `bevy_ecs` world whose `Frame` schedule steps one island per avatar in parallel on its own fork-join pool (ADRs 0103, 0105); a snapshot goes to the render thread, while the network thread talks QUIC and only ever exchanges queues with the simulation (ADR 0140). `node` is one actor per instance that validates and relays quantised poses (ADRs 0138, 0139, 0146, 0149). Remote players are ordinary islands driven by a jitter buffer (ADRs 0142, 0148).

Not there yet: `audio`, `wit`, `script-host` and the hub (`crates/hub`, ADR 0151).
