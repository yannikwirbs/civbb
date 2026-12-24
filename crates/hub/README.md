# civbb-hub

The hub (design doc §12b; ADRs 0151, 0201): one process with an HTTP API on SQLite that knows accounts, their devices and
their friends. Glue crate: no internal dependencies yet. Licence: MIT OR Apache-2.0; no code from `civbb-node`, which is AGPL.

- `server`: accepts connections, within limits on their number, age and slowness.
- `api`: the routes under `/v1`, described by `openapi.json` (also served, as `/openapi.json`).
- `credentials`: challenges, device signatures, session tokens, invite codes.
- `rates`: token buckets per address and per account, and whose address a request counts for.
- `db`: the schema, its versions and every query.
- `error`: every refusal, with its status and code.
- `settings`, `main`: the binary's config file and command line.

```sh
cargo run -p civbb-hub -- serve            # http://127.0.0.1:7780, data in %LOCALAPPDATA%\CIVBB\hub
cargo run -p civbb-hub -- invite           # prints a code for one new account; the hub may be running
```

For more than this PC, put a proxy with TLS on the same machine and name the public host in `hub.toml` (copy
`hub.example.toml`; pass `--config hub.toml` to both commands). With Caddy, which gets the certificate itself, the whole
`Caddyfile` is:

```
hub.example.org {
    reverse_proxy 127.0.0.1:7780
}
```

The proxy must write the client's address into `X-Forwarded-For` (Caddy does; in nginx `proxy_set_header X-Forwarded-For
$proxy_add_x_forwarded_for`). Otherwise all clients share the proxy's rate limits.

The database is `hub.db` in the data folder. To copy it, stop the hub first, or take `hub.db-wal` along.
