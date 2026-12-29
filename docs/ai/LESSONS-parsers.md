# Lessons: parsers and fuzzing

Read before working on parsers of untrusted input, fuzz targets or native (`-sys`) dependencies. Add a line whenever something costs more than one attempt.

- The `gltf` crate (1.4) is not safe on hostile input by itself: its accessor reader uses unchecked arithmetic, `image.source()` unwraps unvalidated fields, GLB parsing underflows on short header lengths, and gltf-json's validation indexes POSITION accessors before checking them. Use `gltf_import::parse` and `accessor.rs`, never `gltf::import` or `Reader`.
- Fuzz in CI: the prebuilt cargo-fuzz (taiki-e/install-action) is a musl binary and defaults to the musl target, which ASan rejects. Pass `--target x86_64-unknown-linux-gnu`.
- Test that hostile-input cases fail for the intended reason (assert the error text); a missing required field can make every case fail early and pass vacuously.
- Pure-Rust parsers still need hostile-input tests: `basisu` 0.1 allocates a KTX2 level's stated uncompressed
  length unchecked (a 1 EB abort from three flipped bits). It also adds the header's `sgdByteOffset` unchecked (an
  overflow panic the CI fuzzer found): check every header range (DFD, KVD, SGD, levels) before calling it, and that the KVD offset and length are 4-byte aligned (its padded cursor underflows otherwise, #67). A test that truncates and bit-flips a small valid file
  a few thousand times finds such things in seconds, on Windows, without cargo-fuzz.
- `cargo fuzz run` on Windows exits `0xc0000135` (STATUS_DLL_NOT_FOUND): put the MSVC ASan runtime on `PATH`
  (`.../VC/Tools/MSVC/<ver>/bin/Hostx64/x64`, holds `clang_rt.asan_dynamic-x86_64.dll`). See `fuzz/README.md`. On the dev machine it is on the user PATH since
  2026-11-06 (`D:/zProgramm/Visual Studio/2026/...`); a shell started before that, or after a toolset update, lacks it.
- `cargo fuzz build` on Windows fails with LNK2001 `main` when a dependency is also a `cdylib` (cargo-fuzz adds `/include:main`
  to every link; `--no-include-main-msvc` breaks the targets instead). Keep such crates out of the fuzz build: `flip-rs` sits
  behind `civbb-client`'s default `parity` feature, which `fuzz/Cargo.toml` turns off.
- C/C++ `-sys` crates may bundle the same third-party code with external linkage: `nv-flip-sys` and
  `basisu_c_sys` both compile tinyexr, so any binary linking both fails with LNK2005. `cargo clippy` does not
  link; build a test binary that pulls in both before settling on a native dependency.
- Local fuzzing on this machine: the MSVC ASan runtime is under Visual Studio 2026 at
  `D:/zProgramm/Visual Studio/2026/VC/Tools/MSVC/<ver>/bin/Hostx64/x64` (find it with `vswhere -latest -property
  installationPath`); prepend that to `PATH` before `cargo +nightly fuzz run`. Seeds that must reach deep paths:
  assert in `fuzz/src/bin/seeds.rs` that they import.
- gltf-json refuses every `extensionsRequired` entry its enabled features do not list, `KHR_mesh_quantization`
  included (no feature exists for it). To accept one the importer handles itself, drop it from
  `extensions_required` in `gltf_import::parse` before `Document::from_json` validates.
- On Windows a panicking fuzz target aborts with `0xc0000409` before libFuzzer writes the crash artifact, and
  `cargo fuzz tmin` can't minimise it. To capture an input, have the target write `data` to a file just before the
  panic (temporarily), or run a scratch test that writes each case before running it.
- meshoptimizer asserts its preconditions in C++ (`target_index_count <= index_count`): debug builds abort the
  whole process (not catchable with `catch_unwind`), release builds compile the assert out. Clamp every argument.
- Validation must check every float of an untrusted shape, not only placements: PhysBone colliders' radius and
  height went unchecked (contact volumes were) until 2026-11-24. A structure-aware mutator (avatar to JSON value,
  set a random leaf to 1e39/-1/u32::MAX, cut or empty a random array, back through `validate`) reaches such gaps
  far more often than CBOR byte flips (about 1,800 of 12,000 cases fail validation, against 129 of 4,000).
- serde `#[serde(flatten)]` silently accepts unknown fields even when the flattened struct has `deny_unknown_fields` (and the outer struct cannot deny them). For a strict parser, take the extra fields out of the JSON object and parse the inner type directly; a test that adds an unknown field catches it.
- Before taking a codec crate, check its age and the bug list of later releases (`ropus` 0.14.0 was a day old, #222).
  CMake is not installed here, so bindings that build libopus with it fail.
- A panic caught with `catch_unwind` still stops libFuzzer. Fuzzing with ASan on this PC needs its DLL on `PATH`:
  `VC/Tools/MSVC/<version>/bin/Hostx64/x64` of the installed Visual Studio. `-s none` does not link on Windows.
- Interpolating HRTF measurements: take a rigid sphere's delay out first (1.7 dB error); leaving it in gives 3.6 dB, finding
  each response's onset 2.8 dB. The openjoc `.ojhrtf` axes are x right, y ahead, z up, the left ear's samples first (#223).
- Dependencies that read untrusted data have advisories too: `cargo deny check licenses advisories sources` (`deny.toml`, nightly
  on GitHub, #259). Its first run found a decompression bomb in the zstd decoder behind every KTX2 texture. After an upgrade of
  `basisu` compare every parity view with the run before (0.1.0 to 0.1.1: all 928 equal).
- `f32::clamp` panics in release too when a bound is NaN or min > max. With bounds computed from content use `.max(lo).min(hi)` (#245).
- A cap per list does not bound the cost of lists that refer to each other (chains over the same bones, tree children playing one
  clip, contacts times cells). Build the worst avatar within the caps and time a frame (#245).
- A fuzz input that lists changes to a base document (8 bytes each) stays valid far more often than flipped CBOR bytes. Keep the
  base small: meshes of 24 vertices took ASan runs from 7 to 29 a second. cargo-fuzz with ASan does run on this PC (#245).
- `bevy_mikktspace` (like the C original) recurses around a vertex and is quadratic in fans, degenerate triangles and welding: a
  large fan overflows the stack. Filter and cap the triangles before the call, as `tangents.rs` does (#251).
- serde reads internally tagged enums into a private tree, out of a custom deserializer's sight, and allocates up to 1 MiB for the
  length each open list or map states: 64 nested maps of a few bytes took 64 MiB (#250).
- To test a memory limit, measure the peak without one, then decode with 1/2 and 4/5 of it. At 1/2 alone a missing charge for the
  block that moves went unseen (#250).
- A sparse glTF accessor without a buffer view states any count in a few bytes: check caps and the expected count before reading it.
  Lists of indices into lists (springs, collider groups, joints) multiply, also when one index is repeated: dedupe the indices and
  count against the cap while the list grows (#255).
- Memory tests relative to the input size: importing a file that is mostly JSON takes up to 65 times its size for the parsed values
  alone, so allow 100 times plus a fixed 1 MiB (#255).
- `axum::serve` (0.8) sets no timer, so hyper's time limit for request heads is off, and it accepts any number of connections. For
  strangers use an own accept loop (`crates/hub/src/server.rs`). A test of a body limit sends one byte too many: with much more, unread
  data can reset the connection and lose the 413 (#273).
- rusqlite without default features has no `prepare_cached`, and `usize` is no SQL type: use `u32` or `i64` (#273).
- A JPEG or PNG of a few MB is no reliable way to reach a time limit, as the decoders are too fast: let an ignored test be the child
  process that hangs (#275).
- Windows looks at a job's processor-time limit only every few seconds: never assert how soon it acts (#275).
- Linux-only code can be tried here: unpack `rust-std-<version>-x86_64-unknown-linux-musl`, pass `--sysroot`, link with the toolchain's
  `rust-lld`, run it in WSL. Outside the repo set `RUSTUP_TOOLCHAIN` (#275).
- A `Document` does not come back from a `serde_json` value (blob ids), so `from_value::<Document>(v).is_err()` proves nothing about the
  field under test: read the part alone and check first that the unchanged one reads, or use CBOR (#300).
- Fuzzing anything that compiles with Cranelift on Windows: run each input on a thread with a big stack (16 MiB); ASan's frames overflow the 1 MiB main thread (#339).
- A `Document` that holds a `BlobId` does not come back from a `serde_json::Value` ("invalid type: sequence, expected 32 bytes"): read only the part under test, and `Role`, which has the tag, not `World` (#348).
- When a file's data says which field a value goes to, validate that the field's type fits; a clamp per field is bypassed otherwise (#351).
