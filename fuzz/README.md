# civbb-fuzz

cargo-fuzz targets for the parsers of untrusted input (design doc §16): `package_decode`, `avatar_validate`
(with the audio clip container), `avatar_run` (what validation lets through, run by a client's systems for a few frames;
`crates/client/tests/hostile.rs` does the same for a second in the gate),
`gltf_import` (which also covers VRM), `compile` (the compiler stages after import, except texture
encoding; they must leave a valid avatar), `ktx2_transcode` (the client's KTX2 to BC7 transcoding), `protocol_decode` (every network message and
stream framing; decoded messages must re-encode to the same bytes), `voice_decode` (a speaker's packets through the jitter
buffer and the Opus decoder), `clip_play` (an avatar's audio clip into the mixer, from anywhere, looping, at any speed), `script_module` (a world's Wasm module, and random host calls with random arguments,
through the script host). Kept out of the main workspace because it needs nightly and libFuzzer.

CI (`.github/workflows/fuzz.yml`) runs each target for a minute on every push to `main` and for longer every night.
Locally:

```sh
rustup toolchain install nightly && cargo install cargo-fuzz
cargo +nightly run --manifest-path fuzz/Cargo.toml --bin seeds
cargo +nightly fuzz run gltf_import
```

On Windows the target exits with `STATUS_DLL_NOT_FOUND` unless the MSVC ASan runtime
(`clang_rt.asan_dynamic-x86_64.dll`) is on `PATH`, for example (Git Bash):

```sh
export PATH="/c/Program Files/Microsoft Visual Studio/2022/Community/VC/Tools/MSVC/14.44.35207/bin/Hostx64/x64:$PATH"
```

A crash leaves its input in `fuzz/artifacts/<target>/`; turn it into a regression test next to the parser.
