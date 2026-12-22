# 0151: The Phase 1 hub is one Rust service on SQLite

Status: accepted
Date: 2026-12-22

## Context

Design doc §14 plans a TypeScript API beside three Rust services, on PostgreSQL, Valkey, NATS and object storage. M1.7
needs far less: friends with accounts, an invite link, a join token, and avatars that load by themselves. A second
language and toolchain, a second gate and four servers would cost more than the hub itself.

## Decision

`crates/hub` (`civbb-hub`, a glue crate, MIT OR Apache-2.0): one `axum` binary with SQLite and a directory of blobs,
sharing `civbb-format` and `civbb-protocol` types. It signs join tokens and serves packages by content id (#212). The
HTTP API is described by OpenAPI from the start, so a TypeScript API or web app can replace or join it later.

## Consequences

- Supersedes design doc §14's service split and data stores for Phase 1. They come back as a decision when there is a
  web app, or more load than one machine takes (Phase 3 or 4).
- SQLite to PostgreSQL is a migration to plan for: plain SQL, no SQLite-only features.
- One gate, one language: `cargo xtask ci` covers the hub.
