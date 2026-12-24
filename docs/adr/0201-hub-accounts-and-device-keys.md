# 0201: Hub accounts are device keys, sessions are random tokens, codes are hashed

Status: accepted
Date: 2026-12-24

## Context

The hub of ADR 0151 needs accounts for invited friends (#273) before instances (#274), packages (#275) and the client's front
end (#276). Design doc §14 plans an identity server with passwords, passkeys and TOTP: far more than M1.7 needs, and e-mail
addresses and passwords are what a small hub should not hold.

## Decision

1. **A device key is the login.** Each device makes an Ed25519 pair and keeps the private half. An account has one or more
   devices (`devices`); this part has no route to add a second one.
2. **Signing in:** the client asks for a challenge and signs three lines: the purpose (`civbb-hub sign in v1`), the host it
   connects to, the challenge. A new account signs its own purpose, and its name and invite code too. The purpose keeps a
   signature from meaning something else. The host, which the client takes from the address it uses and never from the hub, keeps
   another hub from passing a challenge on. `verify_strict` refuses keys that fit several messages.
3. **Challenges** last 60 s and count once. A challenge carries its own expiry and a hash keyed with a secret made at each
   start, so strangers who ask for many cost no memory; only used ones are remembered, until they expire.
4. **Sessions** are 256 random bits for one hour, not signed tokens (PASETO): one process asks its own database, and signing
   out works at once. Join tokens, which a node checks alone, are signed (#274).
5. **Invite codes** are 80 random bits in Crockford's base 32, for one account, 14 days. The operator makes them with
   `civbb-hub invite`, which writes to the same database, so there is no admin API to protect. Accounts make 5 in 30 days.
6. **The database keeps BLAKE3 hashes** of tokens and codes. For random secrets a plain hash is enough. Nothing logs either.
7. **Names** are 3 to 20 ASCII letters, digits and underscores, unique whatever their case: friends are found by typing them,
   and no two look alike. A display name in any script can come beside it.
8. **TLS is the proxy's.** The hub speaks plain HTTP on a local address; Caddy or nginx in front gets and renews
   certificates. The hub believes `X-Forwarded-For` only from `trusted_proxies` (loopback by default), and of it only the last
   entry, which the proxy wrote. Rates count IPv6 by its /64.
9. **Limits:** bodies 4 KiB, heads 16 KiB, 10 s for a request, 1,024 connections of at most 5 minutes; per address 10 requests/s
   and 10 sign-ins a minute, per account 5 requests/s; 500 friends, 50 open questions asked and 200 received. Rates are in
   memory and start anew with the hub.
10. **`openapi.json` is written by hand.** A test compares its operations with the router's table, and the test client checks
    every answer against it. A generator (`utoipa`) would be a dependency and as many lines in attributes.
11. **The schema** has a table of the steps that ran; a hub refuses a database from a newer one. Ids, keys and hashes are hex
    text and times are seconds, the same in SQLite and PostgreSQL.

## Consequences

- Who loses the only device loses the account; the operator can give a new code, not the old name and friends. Adding and
  removing devices is needed before people outside the circle of testers join.
- Who copies the key file is that person until devices can be removed.
- `accounts.age_status` is the hook of D6 (ADR 0001); nothing reads it.
- A block (#204) gets its own table: it has a direction and can exist without a friendship.
- A proxy that is misconfigured puts everybody into one bucket: annoying, not unsafe.
- Supersedes design doc §14's identity server for Phase 1. A web app would need a login that fits browsers.
