# 0252: Textures are unpacked in parallel, and what was transcoded is kept

Status: accepted
Date: 2026-12-27

## Context

Loading avatars (#205, design doc §5 "Streaming / IO") is almost all texture transcoding. Measured on the reference PC, release,
13 real avatars, 277 MB of packages, files in Windows' cache; sums over all 13 on one thread in ms: read 85, verify 101, decode
document 210, validate 6, textures 23,851, model 142. That is 93 textures, KTX2 to BC7, 1,063 MB. The slowest avatar takes 6.1 s,
the slowest texture 1.77 s. A package was one job on an I/O pool of 4 threads that unpacked its textures one after the other: about
12 s until all showed, since the slowest avatar started last. All 93 textures as separate jobs, largest first: 6.6 s on 4 threads,
4.3 s on 8, 2.8 s on 16. BC7 compressed with lz4_flex is 298 MB instead of 1,063 MB; reading, hashing (BLAKE3) and decompressing
all of it takes 0.15 s on 4 threads.

## Decision

- The budget `MAX_TEXTURE_BYTES` holds before anything is decoded: `civbb_texture::plan` reads each texture's decoded size from its
  header alone, in the document's order, and the first that does not fit ends it. A broken texture counts with the size it claims.
- The client unpacks a package's textures on a pool of its own, a quarter of the logical cores, beside the I/O pool's thread that
  loads the package: at most half of the cores, so that frames keep the others. The largest blob starts first. `civbb_texture`
  stays without threads (the hub decodes in a confined process).
- With a cache folder, each texture transcoded from KTX2 is kept as `<cache>/unpacked/<blob hash>.<UNPACKER>.unpacked`: 32 bytes of
  BLAKE3 keyed with the blob's hash, then one lz4 block of all levels. No header: sizes come from the KTX2 blob's own. `UNPACKER` is
  raised when `basisu` or the transcoding gives other texels. PNG and JPEG are not kept.
- The hashes are against damage, not attackers: who can write into the folder can change the client. A stranger cannot put texels
  under another's name, as the name is the hash of the blob, which is checked against the package's manifest.
- The cache is the one of the packages from the hub (ADR 0221), with its own folder, version and ending. The unpacked textures may
  take as much again as the packages (`--cache-limit`, 10 GiB without it; 0 keeps neither).
- Used by the viewer's own avatars with a cache folder, by the folder and hub loaders; never by `read` and `read_named` (parity and
  `measure`), nor for items. Writing happens after the avatar is handed over, on the thread that writes the packages' cache.
- Not built, as no number asks for them yet: smallest mips first, nearest player first, uploads without a stall, thread priorities.

## Consequences

The cache takes up to twice the disk space. The first sight of an avatar still transcodes, now on more threads. Writing scans the
folder once for each file, as for packages, on a background thread. An avatar that leaves before it is written is written all the
same. A client that ends before that transcodes it again next time.
