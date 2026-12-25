# civbb-texture

Decodes the texture blobs of untrusted packages with bounded sizes: PNG and JPEG to RGBA8, Basis Universal KTX2 to BC7
(ADR 0029). Shared library: depends only on `civbb-format`. The hub decodes every texture of an upload with it before it signs
the package, so a file that breaks this decoder breaks there and not in the clients, which use the same one (ADRs 0152, 0210).

- `decode`: one texture, or why not. `decode_textures`: an avatar's, within `MAX_TEXTURE_BYTES` together; what fails is left out.
- `transcode_ktx2`: checks the container, then transcodes with the pure-Rust `basisu` crate. Fuzz target `ktx2_transcode`; its
  damage tests are in `crates/client/tests/view.rs`.
