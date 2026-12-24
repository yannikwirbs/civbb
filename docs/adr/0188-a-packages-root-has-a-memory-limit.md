# 0188: A package's root has a memory limit, kept by our own CBOR reader

Status: accepted
Date: 2026-12-24

## Context

A package's root is decoded before `validate` sees it (review finding U9, #250). Four million empty tags are 4 MB of CBOR and
201 MB of `Vec<String>` while it grows. A root could be 256 MiB, so a stranger's avatar could take 12 GB. A lower limit on the
root alone still leaves about 50 times its size (77 times for empty texts inside a tagged enum).

Real roots, format 37: 22.6 MB for the largest compiled avatar, 34.8 MB for the largest before its compile stages. Most of that
is geometry, which takes less memory than CBOR.

## Decision

**1. `cbor::from_slice` takes a limit on memory** and charges what a value will allocate before it is allocated:

- A list pays for the capacity its `Vec` has, by the size of its element type, and needs room for both blocks while it moves.
- A text pays for its length, a map entry for a whole node, every block for the allocator's header.
- serde reads internally tagged enums into a tree of its own and builds the type from that, where we cannot look. Items in
  there pay a flat 128 bytes, on top of their place in the tree. That is several times what most of them need.

**2. The limits:** `max_root_bytes` 128 MiB (was 256), `max_decoded_bytes` 256 MiB, new, for the manifest and the root.
Geometry that fills 128 MiB needs less than that, so the memory limit only meets roots that are something else.

**3. We read CBOR ourselves.** A wrapper that counts around ciborium has to forward every method of serde's `Deserializer`,
`Visitor` and accessors, and cannot see a text's length before ciborium has copied it. A reader of our own (about 300 lines) avoids
both, borrows texts from the input, and is twice as fast. ciborium still writes, and the file format does not change. The reader refuses what
our writer never writes: indefinite lengths, tags, and texts over 1 MiB.

## Consequences

- While any root is decoded, its value takes at most 256 MiB, plus 1 MiB for one list that has no element yet and a few MiB for
  an error that quotes a long text. The package's bytes come on top; they have limits of their own.
- `crates/client/tests/decode.rs` fills each kind of list in a document with the smallest items and measures the heap. A list
  type that is new to the test's avatar has to be added there.
- A generated avatar with a root of 40 MB, 35,000 curves and 5,000 states needs a limit of 100 MB.
- A type with data inside a tagged enum must have two required fields if lists hold it, or the flat charge is too low (a test in
  `cbor.rs` lists these types). `Box` outside tagged enums is not charged; no type has one. An enum with data that is not
  internally tagged does not decode.
- Decoding time, 45.7 MB root, release build on a busy PC: 110 ms, ciborium 228 ms.
