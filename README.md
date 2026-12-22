# CIVBB

*Chatting in VR but Better* (codename). An open-source social VR platform on a custom Rust + Vulkan engine where every per-avatar system runs as parallel jobs, and existing avatar projects are compiled into an optimised native format instead of emulated.

Status: **pre-alpha.** Nothing to play yet. Phase 0 proved the core idea on 13 avatar exports: compiled, their animators run 3 to 42 times cheaper than in Unity, and none looks clearly wrong at rest next to Unity's render ([ADR 0084](docs/adr/0084-phase-0-gate-passed.md)). Phase 1, a PC client with desktop and VR modes, an instance server, voice and a minimal hub, is in progress.

- Progress: [milestones](https://github.com/yannikwirbs/civbb/milestones) · [current status](docs/ai/STATUS.md)
- Spec: [design doc](docs/design-doc.md) · [architecture](docs/ARCHITECTURE.md) · [decisions (ADRs)](docs/adr/)
- How it's built: [CONTRIBUTING.md](CONTRIBUTING.md) (this project is written almost entirely by AI agents)

## Build

Needs Rust stable (`rustup`). On Windows, the MSVC build tools.

```sh
cargo xtask ci      # the full gate: fmt, clippy, tests, architecture rules, code map
cargo test          # tests only
```

## Licence

Engine, client, SDKs and formats: MIT OR Apache-2.0 ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). The node (instance server, `crates/node`): AGPL-3.0 ([LICENSE-AGPL-3.0](LICENSE-AGPL-3.0)).

Not affiliated with VRChat Inc. Migration works only from source projects creators own; built bundles are never accepted.
