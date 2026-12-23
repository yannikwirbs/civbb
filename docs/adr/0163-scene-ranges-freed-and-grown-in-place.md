# 0163: Scene ranges are freed when avatars leave, and a full scene grows in place

Status: accepted
Date: 2026-12-23

## Context

#138, design doc §6 "Textures and memory". ADR 0104 kept every upload and pooled departed islands' instances per
package until a snapshot overflowed the scene; then the render thread waited for the device, destroyed everything and
uploaded it all again from RAM. In an instance where avatars keep joining and leaving, memory grows with everyone who
was ever there, up to a rebuild that stalls. Two frames are in flight, so nothing may be freed or overwritten the moment
an island leaves. The issue also names a VRAM budget that evicts textures.

## Decision

1. **Buffers hand out ranges** (`civbb_render::pool`): first fit over a sorted list of free ranges, merged on free. A
   package's meshes, materials and textures, and an instance's skinned range and own material records, each go back
   one by one. Bindless slots have a free list. Freeing is `unsafe` ("the GPU no longer uses it"). An empty pool hands
   out ranges in the order the old bump allocator did.
2. **What leaves is retired, then freed.** `Gpu::sync` drops the instances and uploads that a snapshot lacks into one
   list, each with the number of frames submitted so far (`Renderer::submitted`), and frees an entry once
   `Renderer::finished` (the frames' fences, asked without waiting) reaches it. Counting submitted frames, not
   snapshots, stays right when frames are skipped, as in a minimised window.
3. **Joining waits for leaving.** When an island is new and something is retired, the render thread first waits for the
   frames in flight (two at most), so whoever joins takes the room of whoever left and the scene does not grow. An
   upload waits for the queue anyway.
4. **No rebuild.** A pool without room moves to buffers of twice the size, or of what the snapshot needs if that is
   more, with a copy on the GPU; only the buffers that are full move, textures and pipelines stay. The replaced buffers
   are retired like the rest. The skinned buffer is not copied, as every frame skins what it draws. Skinned instances
   hold offsets and take addresses from the scene when recorded. The first snapshot still sizes the scene exactly, so
   parity allocates as before.
5. **No per-package pool of instances, no cache of uploads.** The last island of a package takes its upload along. A
   package that comes back is uploaded again from the texels `Package` keeps in RAM.
6. **The VRAM budget is separate work.** Evicting needs a source for the texels other than RAM (the package file,
   decoded on the I/O pool), something to show until they are back (the small mips), and uploads that don't wait for the
   queue. Nothing here depends on the choice; growing no longer needs the texels in RAM.

## Consequences

- Supersedes point 4 of ADR 0104 (rebuilding) and the free lists of its point 3.
- The scene's use is what the last snapshot shows, plus at most what left within the frames in flight. Its capacity is
  at least that and stays at the largest it needed: buffers don't shrink, and first fit can leave holes that cost one
  more doubling.
- While a pool grows, the old and the new buffer exist together.
- A joining avatar still stalls one frame for its uploads, as before.
