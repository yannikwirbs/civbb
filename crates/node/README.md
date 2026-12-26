# civbb-node

The node (design doc §12, §12b; ADR 0138): one process that hosts many instances and relays their players' traffic
over QUIC. Glue crate: depends on `civbb-protocol` and `civbb-format`, never on `civbb-render`. Licence: AGPL-3.0-only (D3).

- `Node::start`: binds a `quinn` endpoint with a development certificate (`dev`) and opens the configured instances.
- `manager`: opens and closes instances within the node's limits, seats players (ADR 0157).
- `admin`: the HTTP API over it, with a token; `metrics`: counters and their Prometheus text.
- `door`: checks a hub's join tokens, each once (ADR 0204); only on a node with a `hub_key`.
- `connection`: one task per client: hello and version negotiation, join, leave on the control stream; pose
  datagrams forwarded to the instance.
- `instance`: one actor task per instance: assigns player ids, announces joins and leaves, applies poses and relays
  them to the other players on a 60 Hz tick.
- `items`: the packages players may spawn, from a folder; `things`: what became of them in an instance, who holds what and
  what is allowed (ADR 0217).
- `interest`: how often a receiver hears a sender, by distance (ADR 0156).
- `validate`: what is accepted from a client (ADR 0146).
- `dev`: the self-signed certificate, kept in a file (ADR 0181), and the client config that trusts it. A hub
  hands the certificate out with its join tokens.

```sh
cargo run -p civbb-node -- serve --listen 127.0.0.1:7777 --instance 1 --cert target/node.der
```

With a config file (copy `node.example.toml` to `node.toml`) the node has an admin API, which the other commands use:

```sh
civbb-node serve --config node.toml
civbb-node open 2 --max-players 20
civbb-node instances
civbb-node players 2
civbb-node close 2
civbb-node metrics
```

For instances that a hub opens, see `crates/hub/README.md`.

`cargo bench -p civbb-node --bench load` measures a full instance (`docs/load-test.md`).
