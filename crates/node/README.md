# civbb-node

The node (design doc §12, §12b; ADR 0138): one process that hosts many instances and relays their players' traffic
over QUIC. Glue crate: depends on `civbb-protocol`, never on `civbb-render`. Licence: AGPL-3.0-only (D3).

- `Node::start`: binds a `quinn` endpoint with a development certificate (`dev`) and opens the configured instances.
- `connection`: one task per client: hello and version negotiation, join, leave on the control stream; pose
  datagrams forwarded to the instance.
- `instance`: one actor task per instance: assigns player ids, announces joins and leaves, applies poses and relays
  them to the other players on a 60 Hz tick.
- `interest`: how often a receiver hears a sender, by distance (ADR 0156).
- `validate`: what is accepted from a client (ADR 0146).
- `dev`: a self-signed certificate per start and the client config that trusts it (hub-issued certificates and join
  tokens are M1.7).

```sh
cargo run -p civbb-node -- serve --listen 127.0.0.1:7777 --instance 1 --cert target/node.der
```

`cargo bench -p civbb-node --bench load` measures a full instance (`docs/load-test.md`). The manager's API and metrics
(#189) come next.
