# Lessons: textures

Read before working on atlasing, mips, KTX2 or the Basis Universal encoder. Add a line whenever something costs more than one attempt.

- `basisu_c_sys` (Basis Universal encoder) runs bindgen at build time: it found Visual Studio's libclang without
  `LIBCLANG_PATH`. Its `default-features = false` build fails (transcoder code compiled out but still referenced):
  keep the defaults and add `encoder`. Its own threading (`BU_COMP_FLAGS_THREADED`) makes UASTC RDO output differ
  between runs; without RDO (quality 100 UASTC, every XUASTC) the bytes are those of one thread and an encode is
  about 3x faster on 16 threads (ADR 0328, a test holds it).
- Unity-exported UVs often sit a whole tile off 0..1 (AliciaSolid's V runs 1 to 2); with a repeating sampler
  that is equal to 0..1, so check "each triangle in one unit tile", not "inside 0..1".
- An XUASTC encode takes 280 to 365 bytes per texel on avatar textures and 520 on noise (~6 to 9 GB at 4096);
  UASTC far less. One encode per core (16) committed 51 GB and swapped the reference PC, four at 4096 took 17 GB:
  bound the texels in flight, not only the threads (`texture::MAX_TEXELS`), in throwaway studies too, and check a
  long run's memory (`Get-Process ... PagedMemorySize64`) in its first minutes. `source_memory` can't see it (C++).
- `basisu_c_sys` details: in 2D mode `set_image_slice(i)` for i > 0 supplies mip i (then leave out the GEN_MIPS
  flags); unified UASTC quality below 100 turns RDO on, and a low-level RDO lambda needs `quality_level = -1`.
  ETC1S's quality setting barely changes its error (its ceiling, not a knob). `basisu` 0.1 multiplies the KTX2
  header's level, layer and face counts unchecked (XUASTC path): the client checks them first.
- GPU blitted mips and offline mips of the same image differ visibly in FLIP (0.006 to 0.017 on textured avatars):
  when two paths must render alike, give them one mip function (`civbb_core::mips`), not two filters that "should"
  match. To isolate codec error from mip error, decode the codec's level 0 back to PNG and let both sides mip it.
- Size budgets per texture: an atlas PNG written with fast compression is larger than the textures it replaces and
  lets a bigger codec "fit"; compare like with like (best-compressed PNG).
- `local_avatars_atlas_and_shrink` is `#[ignore]`d (two minutes of codec-ladder encodes, and CI has no corpus/local):
  run it with `--ignored` after changing `atlas` or `texture`.
- `basisu` 0.1's XUASTC-to-BC7 weight `16 - fx - fy + w11` wraps below zero in u32 and comes back to 0..=16, so dev
  overflow checks panicked on Cokoro (#153). The root `Cargo.toml` turns them off for `basisu` in dev (release
  behaviour); the fuzz workspace still has them, so a fuzz crash at `bc7_fast.rs:48` is this known wrap.
- `compress_cached` drops every blob no texture holds: add other blobs (audio clips) after it. Editing the pipeline's
  `texture.rs` invalidates the whole texture cache (ADR 0097).
- Any edit of `pipeline/src/texture.rs` empties the texture cache: put import-only decoding elsewhere (#271).
- `image::imageops::resize` holds an f32 image of one image's width by the other's height, gigabytes for hostile sizes; `sample_bilinear` per
  texel holds nothing (#281).
- lilToon has two kinds of map: `LIL_SAMPLE_2D(tex, samp, fd.uvMain)` is on the main tiling alone, `LIL_SAMPLE_2D_ST(..., fd.uvMain)` on its own
  over the main one. Read the macro, not only the inspector's `[NoScaleOffset]` (#288).
