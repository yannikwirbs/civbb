# 0157: The node's manager: limits, a local admin API and a config file

Status: accepted
Date: 2026-12-22

## Context

Design doc §12b: one binary runs many instances with capacity limits (cores, bandwidth, player count), has a CLI and
Prometheus metrics, and the hub asks its API to create an instance. It leaves open how the limits work, what the API
is, and who may call it. The load test (`docs/load-test.md`) says what an instance costs: 10 to 17 MB/s and about half a
core when full; bandwidth runs out first.

## Decision

1. **Limits** (`manager::Limits`): instances and players per node are counted; a player's seat is a semaphore permit
   held as long as it is in an instance. **Egress is measured, not reserved:** while more bytes left the node over the
   last 3 s than the limit, nobody joins and no instance opens. Reserving for the worst case would refuse the eighth
   instance of five friends on a Gbit/s. Those already in stay, so the operator sets the limit below the uplink.
   **Cores** are the number of Tokio worker threads: a hard cap instead of a refusal.
2. A client is refused with `Refusal::Full` for the node as for an instance, and may try another instance on the same
   connection. An instance's players are told `Refusal::Closed` (new, tag 6, in version 1 as ADR 0148 point 7 allows)
   when it closes, then disconnected.
3. **Admin API:** HTTP/1.1 with JSON (`axum`, as the hub, ADR 0151): list, open and close instances, list players,
   metrics (`admin.rs` has the table). Every request, metrics included, needs `Authorization: Bearer <token>`;
   Prometheus can send one. The caller picks instance ids, since the hub names instances. It is off unless configured.
4. **Plain HTTP on a local address.** An operator who needs it from elsewhere puts a proxy with TLS before it. How the
   hub reaches nodes is decided in M1.7.
5. **The token** is 32 random bytes in a file made at the first start, readable by its owner only on Unix; on Windows it
   has the directory's permissions.
6. **Config file:** TOML, unknown keys refused, every key in `node.example.toml`; `serve`'s flags win over it. The CLI's
   other commands (`instances`, `players`, `open`, `close`, `metrics`) read the same file for address and token.
7. **Metrics** are written by hand in Prometheus' text format: about ten counters need no library.

## Consequences

- New dependencies of the node: `axum`, `toml`, `serde`, `serde_json`, `getrandom`.
- The connection cap (ADR 0149 point 3) is the node's players plus 64, no longer its instances' capacity.
- The egress number lags by up to 3 s: a rush of joins can pass the limit by what those players cost.
- Instances live in memory only: a restarted node opens those in its config file, the hub reopens the others.
- `players` shows IP addresses to whoever holds the token, the node's operator, who sees them anyway (§12b).
- Not here: the web dashboard, registration and roles (Phase 3), Docker (#194).
