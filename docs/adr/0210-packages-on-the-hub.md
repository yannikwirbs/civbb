# 0210: Uploads are checked in a process that limits itself, then signed over the same manifest

Status: accepted
Date: 2026-12-25

## Context

ADR 0152 decided that creators compile, and the hub checks and signs. #275 builds that: upload, check, sign, serve, load. Left open
were how the check is contained on Windows and Linux, how the hub finds what breaks a client's decoder without being one, who may
download, how a client comes to trust the hub's key, and which HTTPS client `civbb` and the game use.

## Decision

1. **`civbb-hub check` is the checker:** the hub starts its own program once per upload, one at a time, with the file as standard input
   and one line of JSON as the answer. It has no path, no key and no database.
2. **The checker limits itself before it reads a byte.** On Windows a job object: memory (committed), processor time, one process. On
   Linux `setrlimit`: address space, processor time, no new process, no written file, and no new file descriptor, so neither
   files nor sockets. The hub adds a limit of real time and ends the checker with the request. Limits set by the parent would leave a gap
   after the start on Windows, or need `unsafe` code between fork and exec on Linux; what runs before the limits is our code
   without input. Defaults: 1,536 MiB and 60 s for packages up to 200 MiB. A process that dies or gives no answer means a refusal.
3. **What passes:** the bounded reader; one possible encoding of the manifest (else the content would have two ids; every reader
   checks that now); the caps; the audio clips' framing; every texture decoded, all within the 2 GiB that a client takes; no blob that the
   avatar does not use, so the hub is no store for anything else. A cost in the header must be the one the hub counts, which has
   nothing measured. The counted cost goes into the database and the list, not into the manifest.
4. **One decoder:** `civbb-texture` is a crate of its own, used by the client and the hub. It and the hub's client (point 8) are a new layer,
   shared libraries: glue crates may use them, they use only leaf crates.
5. **The hub replaces the signature** in the file by its own over the same manifest, with `package.key`, and nothing else is signed with
   that key. The creator's signature is not looked at: the session says whose upload it is.
6. **Files lie in `packages/<content id>.civpkg`,** rows in the database. Several accounts can have the same package; when the last one
   removes it, the file goes. An account has 20 packages of 1 GiB together, uploads one at a time and downloads eight.
7. **Downloading needs a session** but no relation to the owner: whoever meets the avatar needs it, and the hub cannot know whom
   somebody met. Strangers get nothing, even with an id: packages hold bought models.
8. **`civbb-hub-client`** signs in, uploads and downloads, for `civbb` and the client (#276). It uses `ureq` with rustls (ring, as the rest), blocking, as its
   callers have threads for it, and the system's certificate store: no list of roots to keep up to date. Plain HTTP only to this PC.
9. **The client asks the hub for its package key** over that connection and trusts it beside the keys of `--key`. The signature then
   protects what comes any other way: the cache, a file from a friend, a CDN later.
10. **A slow body is not an old connection:** a transfer may take the time that 128 KiB/s need, whatever the usual limits on requests and
    connections (ADR 0201 point 9).

## Consequences

- Parts stay possible (#287): `/v1/packages/{id}` leaves room for `Range` and for routes below it, and the signed manifest lists each
  blob by hash, so one can be fetched and verified alone. A cheap version of an avatar can be a package with an id of its own.
- The limits contain a decoder that takes too much or crashes. They are no sandbox against one that is taken over: on Windows it could
  still read files. The decoders are Rust, and hubs for more than friends should run on Linux in a unit with its own confinement.
- Opus packets are not decoded by the check, only their framing.
- One check at a time: uploads wait for each other, up to a few minutes.
- A new `package.key` makes every stored and cached package worthless until it is uploaded again. Keep a copy of the file.
- Deleting an account (#277) leaves its packages without an owner; `Db::owned_packages` and `Store::sweep` remove them, as at each start.
- A new `FORMAT_VERSION` leaves old packages on the hub that no client reads (ADR 0152 point 6).
- The client's cache grows without a limit.
