# 0180: An avatar that does not fit in video memory is left out

Status: accepted
Date: 2026-12-24

## Context

Any failed allocation of video memory ended the client, also one for someone else's avatar (#246). One package may take
several gigabytes, so a few heavy or hostile avatars closed everyone's client, and rejoining did not help while they were
there. A full bindless array (4096 textures) panicked. Vulkan guarantees that running out of memory damages nothing that
exists: the device works on.

A budget with eviction is #228. It makes a failure rarer, not impossible: other programs use the card too.

## Decision

1. `Error::Memory` means "no room, nothing is broken": a failed allocation, Vulkan's two out-of-memory results, and no free
   texture slot. Whatever returns it has taken nothing.
2. When an island's upload or instance fails with it, `Gpu::sync` frees what was made for it, says so on stderr and draws
   the others. The shared buffers give back the room they grew for it, as soon as the smaller ones fit beside them.
3. A package whose upload failed is refused as a whole; when only one more instance failed, that island is. Both hold
   while the snapshots have an island of it, so a hopeless upload is not repeated every frame. When it leaves and comes
   back, it is tried again.
4. If the room for all who join at once can't be had, or not twice the old size, each takes what it needs.
5. The last texture slot is for the UI's glyph atlas: avatars cannot take it.
6. `Context::limit_memory` makes allocations fail past a number of bytes. The tests use it instead of filling a card; #228
   can build its budget on it and on `Context::memory`.

Not taken: showing the placeholder instead (it needs memory too, and the lack is worth seeing), and trying again whenever
someone leaves (each try may stall the render thread for a second; #228 will know the sizes beforehand).

## Consequences

- The player may be the one left out: they see the world without their own body.
- An error for memory that a frame itself needs (transient images, the mirror, the glyph atlas, a swapchain) still ends the
  client. #228 should keep some room free for those.
- The draw list keeps the few kilobytes it grew for a refused avatar.
