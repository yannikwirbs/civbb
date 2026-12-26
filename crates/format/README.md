# civbb-format

One job: define the content format every other crate agrees on (design doc §9).

- The data model as plain serde types: `Document`, whose `Role` is an `Avatar` or an `Item` (ADR 0217).
- Runtime packages: a CBOR manifest signed with Ed25519, listing BLAKE3-addressed blobs.

No internal dependencies, no engine types. Readers of untrusted packages verify the signature before decoding and every blob hash before use.
