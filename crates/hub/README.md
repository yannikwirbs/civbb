# civbb-hub

The hub (design doc §12b; ADRs 0151, 0201, 0204, 0210, 0215, 0216, 0226, 0228, 0231): one process with an HTTP API on SQLite that knows accounts, their devices and
their friends, opens instances on nodes, signs the tokens to join them for whom their type and owner let in, and checks, signs and serves avatar packages. Glue crate:
depends on `civbb-protocol`, `civbb-format` and `civbb-texture`. Licence: MIT OR Apache-2.0; no code from `civbb-node`, which is AGPL.

- `server`: accepts connections, within limits on their number, age and slowness.
- `api`: the routes under `/v1`, described by `openapi.json` (also served, as `/openapi.json`).
- `credentials`: challenges, device signatures, session tokens, invite codes.
- `nodes`: the configured nodes and what the hub asks of their admin APIs; `keys`: the keys that sign join tokens and packages.
- `packages`: the files of packages; `check`: the process that checks an upload, within limits it gives itself.
- `whereabouts`: who is in which instance, for their friends, unless they hide.
- `tidy`: what the hub does by itself every minute: asks nodes who is there, closes instances that nobody has been in for 15 minutes, and has nodes close those
  that are gone here, and remove accounts that are gone or lost a device (ADR 0223), or whom an instance keeps out. It tells them who is muted (ADR 0233) and whom
  accounts have blocked (ADR 0245).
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

The database is `hub.db` in the data folder. To copy it, stop the hub first, or take `hub.db-wal` along. `join.key` beside it
is secret: whoever has it can join every instance of the hub's nodes as anybody. So is `package.key`, whose packages every client of
the hub trusts; keep a copy, since without it all packages have to be uploaded again.

Who lost the only device of an account asks for it by name on a new one, which shows a code for 15 minutes. If you are sure who it is, give the
account to that device; all others lose it:

```sh
cargo run -p civbb-hub -- recover --name anna --code ABCD-EFGH    # the hub may be running
```

### Linux or Windows

A hub for friends runs on both. **A hub that strangers can upload to runs on Linux:** there the process that checks an upload can open no file and no
connection, whatever a package does to it. On Windows it only has limits on memory, time and processes, and could read the
hub's files if a decoder were taken over (ADR 0275).

`civbb-hub.service` is a systemd unit that gives the hub a user of its own and lets it write nowhere but in its data folder:

```sh
sudo useradd --system civbb-hub
sudo install -m 755 target/release/civbb-hub /usr/local/bin/
sudo install -D -m 644 hub.toml /etc/civbb/hub.toml      # with data = "/var/lib/civbb-hub"
sudo install -m 644 crates/hub/civbb-hub.service /etc/systemd/system/
sudo systemctl enable --now civbb-hub
sudo -u civbb-hub civbb-hub invite --config /etc/civbb/hub.toml    # as that user, so that the database stays its own
```

## Nodes

A node hosts the hub's instances once each knows the other:

1. `civbb-hub key` prints the public key of the hub's join tokens. Put it into the node's `node.toml` as `hub_key`, with an
   `[admin]` section, `cert = "node.der"` and no `instances` (`crates/node/node.example.toml`), and start the node.
2. Name the node in `hub.toml` under `[[nodes]]` (`hub.example.toml`) and start the hub.

From then on the node lets in only who has a token of this hub. To try it with two players on one PC, make a code for each with
`civbb-hub invite` and start two clients. Both take `http://127.0.0.1:7780` as the hub's address and a name with a code; one opens an instance,
presses Escape and copies a link, which the other enters:

```sh
civbb-client
civbb-client --data out/ben      # a second PC, as far as the hub knows
```

Friends: on one, choose "Friends", type the other's name and "Ask to be friends"; on the other, choose "Friends", the name, "Accept". Once
the first has opened an instance that lets friends in, its page has "Go there" for the second, also from an instance of their own.

Blocking: in the instance menu "Voice", "Players", the name, "Block", "Yes, block", or "Block" on a friend's page; neither sees or hears
the other then, and who opened an instance keeps the other out of it. "Friends", "Blocked" lifts it.

Avatars: drop your `.civpkg` onto the client's window, or paste its path on the page "Avatars" (`civbb upload` does it from the
command line). On the start page or an instance's, choose "Avatars" and the name; you wear it at once and
at every later start, and others in the instance see it. "The plain avatar" goes back.

`examples/visit.rs` does the same without the start screen, for `civbb-client view` with its flags:

```sh
cargo run -p civbb-hub --example visit -- anna --invite <code of civbb-hub invite>  # an account, an instance and a link to it
cargo run -p civbb-hub --example visit -- ben --invite <another code> --link '<the link>'
civbb-client view --avatar lean --world --ticket out/anna.ticket                    # within a minute of the first line
```

## Packages

An account uploads avatars that `civbb build` made, from the start screen or with `civbb upload`. The hub starts itself once more for each (`civbb-hub check`), in a process that limits
its memory and time before it reads the file, and signs what passes. `[packages]` in `hub.toml` sets how much accounts may keep and
what a check may take. A package of an older format version than the hub's stays, is listed as `outdated` (no client reads it: build and
upload again) and does not count against what an account may keep. The files are in `packages` in the data folder. A proxy must let bodies of `mib` pass (Caddy does; nginx needs
`client_max_body_size` and `proxy_request_buffering off`).

```sh
civbb upload avatar.civpkg --hub https://hub.example.org --account out/anna.key   # the key that examples/visit.rs made
civbb uploads --hub https://hub.example.org --account out/anna.key                # the account's packages with their ids
civbb-client view --avatar lean --world --ticket out/ben.ticket --cache cache --hub https://hub.example.org --account out/ben.key
```
