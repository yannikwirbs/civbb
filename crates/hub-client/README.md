# civbb-hub-client

The other end of the hub's API (`crates/hub/openapi.json`), for `civbb` and the client. Shared library: depends only on
`civbb-protocol`. Blocking calls over HTTPS with `ureq` and the system's certificates (ADR 0210); plain HTTP only to a hub on this PC.

- `Hub::new(url, device key)`: signs in at the first call that needs a session, and again when it has ended.
- `ask_to_be_added` (on a new device: a code to show), `add_device`, `devices`, `remove_device`, `delete_account` (ADR 0215).
- `register` (an account from an invite code and a name), `account` (whose this device is; `unknown_device` if nobody's).
- `sign_out`; `invite`: a code with which somebody else makes an account.
- `open_instance` (for a `Kind` of people), `instances`, `close_instance`; `link` makes a `Link`, the text that people pass on, and `enter` uses one. `ticket` is what
  one join takes; after a lost connection ask for another one (ADR 0204). `leave` takes a guest off the list for good.
- For the owner of an instance: `lock`, `kick`, `ban`, `unban`, `banned` (ADR 0226).
- `name_moderator`, `remove_moderator` for its owner; its moderators may use the calls above too, and `moderators` (ADR 0231). `Instance::role`
  says what the account may do.
- `mute`, `unmute`, `muted` for owner and moderators: whom nobody hears in the instance (ADR 0233).
- `friends`, with who is online and the instance if one may join it (`Presence`, a minute or two old; `ticket` joins), `ask_friend`,
  `accept_friend`, `remove_friend`; `hide` and `hidden` (ADR 0228).
- `packages`, `upload`, `remove`, `download`, `package_key`. What `download` returns is only as good as the hub: the caller checks
  signature and id.
- `device_key`: the file with an account's key, 64 hex digits, as `crates/hub/examples/visit.rs` writes it.
- `Error::again`: whether, and after how long, trying again makes sense. `Error::is`: the hub's code for a refusal. An error's text is for
  people.

What a hub answers is checked before a caller gets it: size, ids, names, addresses, length of lists (`tests/lies.rs`). Tests against a real hub
are in `crates/hub/tests` (`library.rs`, `fetch.rs`).
