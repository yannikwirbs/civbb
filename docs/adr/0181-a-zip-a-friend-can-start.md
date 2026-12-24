# 0181: A zip a friend can start, a certificate that stays, a version for every wire

Status: accepted
Date: 2026-12-24

## Context

The first meeting over the internet (#202, #257) needs programs that somebody without build tools can start, and a node whose
certificate does not change with every start. The wire changed in place several times while its version stayed 1 (ADRs 0141
to 0177), so two builds from different days disconnected each other for malformed messages. Design doc §19 wants nodes to
serve the previous client version too.

## Decision

1. **`cargo xtask pack`** writes `target/pack/civbb-<commit>.zip`: both programs, the OpenXR loader, `host.cmd`, `join.cmd`,
   a one-page `README.txt`, an empty folder `shared` and the licences. It is made on the host's PC and passed on by hand;
   nothing is published.
   - The programs link the C runtime statically, since a friend's PC may lack Microsoft's redistributable, and paths of the
     build PC are remapped. The step fails if a file in the zip names the user's or the repository's directory or holds a
     private key. These flags get a target directory of their own (`target/pack-build`).
   - **The OpenXR loader is built from the Khronos sources in the crate `openxr-sys`** (Apache-2.0 OR MIT), which is in our
     dependencies anyway, by calling the MSVC compiler directly: no CMake, no download, and no copy of SteamVR's.
2. **`shared` holds all that people exchange** until the hub does it (#212): packages, public keys, `node.der`. `join.cmd`
   joins the keys into one file and lets people pick their avatar from a list. `view --cache` therefore finds packages by
   the content id in their head (`Package::peek_id`), whatever the file is called; no new option was needed.
3. **The node keeps its certificate and private key in one file,** by default `node.pem` in `%LOCALAPPDATA%\CIVBB` or
   `~/.local/share/civbb` (`--identity`, `identity`), made at the first start. Not beside the program or `node.der`: that
   folder is zipped and sent. A damaged file is an error, not a reason for a new certificate, which would lock friends out.
   `Config::identity` is `None` by default, so tests still get a fresh one.
4. **`protocol::VERSION` is 2 and rises with every change of the wire.** `tests/golden.rs` holds a table of versions and a
   hash each, over the golden bytes, the tags that exist, the bounds and the pose's steps; the gate fails when the hash of the
   newest line no longer fits. Lines that were pushed are never edited.
5. **`Hello` and `Refused(Version)` are frozen as whole frames,** with the ALPN, so that a node can answer any client. What a
   later hello needs goes into a new message after the welcome. The refusal says who has to update.
6. **`OLDEST` is `VERSION`,** which deviates from design doc §19: the codec reads one encoding, and before there are releases
   nobody needs another. Serving the previous version is decided with the first public release.
7. **Notices** are collected by our own 150 lines (`notices.rs`) from the crates' sources instead of cargo-about: it needs no
   tool on the host's PC or in CI, and finds the texts of C libraries inside crates. A crate without a licence file gets the
   standard text if it is MIT or Apache-2.0, else the step fails. The node's source is named by commit (AGPL-3.0).
8. **A nightly job** (`release.yml`) runs `pack` and builds the `profile` feature. It keeps no zip: nobody would use it.

## Consequences

- Everybody in a session needs the same zip. A changed wire says so clearly instead of failing.
- Changes of meaning alone (what a flag stands for) are not seen by the hash; reviewers still have to think.
- The zip is not signed, so Windows warns at the first start; the guide says what to click. Signing comes with releases.
- The file `node.pem` identifies the host. Losing it means handing out a new `node.der`.
- Showing the notices inside the client is left of #234.
