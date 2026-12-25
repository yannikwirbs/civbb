# civbb-hub-client

The other end of the hub's API (`crates/hub/openapi.json`), for `civbb` and the client. Shared library: depends only on
`civbb-protocol`. Blocking calls over HTTPS with `ureq` and the system's certificates (ADR 0210); plain HTTP only to a hub on this PC.

- `Hub::new(url, device key)`: signs in at the first call that needs a session, and again when it has ended.
- `ask_to_be_added` (on a new device: a code to show), `add_device`, `devices`, `remove_device`, `delete_account` (ADR 0215).
- `packages`, `upload`, `remove`, `download`, `package_key`. What `download` returns is only as good as the hub: the caller checks
  signature and id.
- `device_key`: the file with an account's key, 64 hex digits, as `crates/hub/examples/visit.rs` writes it.
- `Error::again`: whether, and after how long, trying again makes sense.
