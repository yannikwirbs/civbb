# State

What exists, by area. Read the section for the area you touch; update it when that area changes.

## Unity exporter and ground truth

- Exporter (#36) runs in the VRChat SDK host project `corpus/local/unity-export-vrc` (Unity 2022.3.22f1, SDK
  3.10.6; #37 closed) on all 11 local avatar packages (5 earlier Booth plus Cokoro, Little Blackbird, Ostgaroa,
  inuinu, KohzieBoi, Megumi); 13 exports in `corpus/local/unity-glb/` all import and build (table on #36). VRChat
  components are read by type and field name, no SDK reference (ADR 0042): descriptor playable layers (groups
  Base, Additive, Gesture, Action, FX; Action starts at 0; SDK default layers and proxy clips referenced, not
  copied; each layer's mask intersected with its group's descriptor mask, #80), behaviours, viewpoint, visemes, blink, eye look, expressions, PhysBones and colliders, contacts, VRChat
  constraints. The descriptor's 14 standard colliders (computed by the SDK's `UpdateAutoColliders`, without it sized by us) export as
  `X_contacts` senders with VRChat's body-part tags (ADR 0061), its hands and fingers also as `X_dynamics.global` with each PhysBone's `touch` from `allowCollision` (ADR 0256); an author's up to four global colliders as `X_dynamics.shared` (ADR 0264). Material-slot curves (`m_Materials.Array.data[n]`) export as `Property::MaterialSlot` keyed by glTF
  material index (ADR 0059, format v20); other object-reference curves are skipped and counted. State and blend
  tree child mirror flags and the mirror parameter export too (ADR 0060, v21). `X_avatar` carries muscle frames and the face. Unity constraints export the target's local
  transform as at-rest (`Object.Instantiate` resets it). `Batch.Import` survives the SDK's domain reload.
  Textures other than PNG/JPEG (PSD, TGA) are re-encoded as PNG from Unity's import (readable, uncompressed, then
  restored); normal maps in those formats are still skipped.
- For creators (#260, ADR 0261): *Tools > CIVBB > Export avatar* (`Editor/AvatarWindow.cs` over `Editor/AvatarExport.cs`)
  writes a copy of the chosen avatar at the origin (its own scale), runs `civbb build` as a separate program and shows what
  was left out and the report. Key `signing.key` and texture cache in `%LOCALAPPDATA%/CIVBB`. Test: `ExportWindowCase.Run`
  `-civbbExe <civbb.exe>` (`tools/unity-truth`); the window itself has not been clicked through by a person.
- Worlds (#343, ADRs 0288, 0292): *Export world* (`Editor/WorldExport.cs`) writes the open scene (stations, spawn, `WorldRules`, audio,
  level 0 of LOD groups, UdonSharp scripts) and runs `civbb build --world`. Scripts (`Editor/ScriptExport.cs`): `world.json` from the
  C# components, compiled with Unity's .NET by `script-compiler.dll --reach` (`src/Reach.cs`), which has to lie in `script-compiler/`
  beside `civbb`; `X_scripts` (ADR 0294, `Editor/ScriptScene.cs`, only if the module is made): the components of ADR 0291's kinds with what differs from the defaults (VRChat's pickups, found by name: kind 11, properties 19 to 22), and the materials, meshes, textures and clips that fields or those values name (`{"asset": n}` in `world.json`; a mesh nothing shows is on a hidden node after all others). Other assets are null and counted. Tests: `WorldExportCase.Run -civbbExe <abs> -civbbOut <abs>` and
  `WorldScriptsCase.Run` with `-civbbCompiler <abs script-compiler.dll>` besides, on `Assets/WorldScripts` (our own stand-ins, no SDK);
  their outputs are `crates/pipeline/tests/unity/world.*` and `scripted.*` (`tests/unity_world.rs`).
- Without the SDK (#217, ADR 0258): `Batch.Import` imports a rewritten copy of the package (`Editor/StandInPackage.cs`: script references whose fileID is
  the MD4 rule's for a class we know now name ours), and `Runtime/` has those classes with VRChat's simple and field names; `VrcExport.TypeName` gives
  the name each stands for. The rewriting also adds the SDK's `proxy_*` clips (empty), three blend trees (ours) and three masks that the package refers to
  (`Editor/SdkAssets.cs`, ADR 0259). Standard colliders are the file's, else sized from the skeleton (`Editor/StandardCollider.cs`). Compared on all 13
  local exports: the same `X_*` but for the trees' children and those sizes. Test: `StandInCase.Record` (`tools/unity-truth`), `crates/pipeline/tests/standin.rs`. No avatar
  at hand has contacts, locomotion control, play audio, or Parent, Aim or LookAt constraints.
- Audio (ADR 0162): `AudioExport.cs` writes AudioSources and every clip they or a play audio behaviour use as `X_audio`,
  16-bit WAV in buffer views. Clips are reimported as PCM for the read, then their `.meta` is put back byte for byte. Missing
  or unreadable clips share an empty "(none)" clip. Muted sources are counted in `civbb_dropped`; disabled ones carry `enabled: false`.
  `BehaviourExport.PlayAudio` maps the state behaviour (names from public MIT tools, not yet checked against the SDK's
  class; no local avatar has one). KohzieBoi's export has its one source, on the root, played once on spawn.
- Materials (ADR 0043): `X_toon_material` is the material as Unity saved it plus the shader GUID; the importer
  fingerprints GUID (lilToon variant table), name, markers, and maps lilToon, Poiyomi, UTS2, MToon, Standard,
  VRChat Mobile, TSF and unlit to Toon/PBR/Unlit (`gltf_import/unity_material.rs`). Toon materials name their light
  model (ADR 0050): lilToon, Poiyomi, UTS2 clamp light plus ambient (lilToon between `_LightMinLimit` and
  `_LightMaxLimit`, animatable, ADR 0054); MToon, VRM and VRChat Mobile add the ambient (Toon Standard clamps unless
  `_LimitBrightness` is off, and shades by its `_Ramp` with an albedo-coloured shadow, #105). Matcaps add, multiply
  or replace (MatCap Lit multiplies, ADR 0051) with a tint and a mask (lilToon `_MatCapColor`/`_MatCapBlendMask`,
  Poiyomi's add/multiply/replace weights and emission, both its matcaps, slots on their `_<Slot>UV`, #106, ADR
  0053); lilToon rim shade, the emission gradient and `_EmissionMainStrength`
  (ADRs 0052, 0053). Plain colours linearise as Unity does (`pow(x, 2.2)` above 1); `[HDR]` ones (lilToon, Poiyomi
  emission, UTS2 emissive) are taken as saved (ADR 0062), converted where a clip animates them (ADR 0173). lilToon's shadow ramp in
  half-Lambert terms, shadow bands (strength, second shadow, main strength, border colour), rim ramp and masks, and
  emission main strength times the full albedo (ADR 0057), main texture tone correction (ADR 0058, format v19). Scores
  on #82 and #87. From each shader's source (#101): Mobile Toon Lit and MatCap Lit unshaded with no colour or
  emission; Toon Standard's emission times `_EmissionStrength` (its ramp is #105); lilToon's outline colour times
  `_OutlineTex` (`Toon::outline_tex`, format v23); UTS2's shade from `step - feather` to `step` in half-Lambert terms
  plus its second shade as lilToon's second band; Poiyomi without a `_ToonRamp` texture unshaded; TSF an unlit
  matcap (light clamped to exactly 1) times the texture by keyword.
- Verified against Unity (`tools/unity-truth/Assets/Editor/Exported.cs` records into `corpus/local/unity-truth`,
  `crates/pipeline/tests/unity_export.rs` compares, local only): muscle, rotation, Euler, scale and blendshape
  curves of HAOLAN, Tessakuchan, Cokoro, Little Blackbird and Yumeka clips exact; 10 Unity constraints within
  0.0002 degrees; Yumeka's 4 VRChat constraints evaluated by the SDK's own editor runtime within 0.0001. The SDK
  runtime is the ground truth for #75: `tools/unity-truth/Assets/Editor/VrcConstraints.cs` (73 generated
  constraint-option cases, ADR 0046) and `VrcContacts.cs` (39 contact cases, ADR 0047) run in the SDK host project
  by reflection and write committed goldens (`crates/anim/tests/unity/vrc_constraints.json`,
  `crates/dynamics/tests/unity/vrc_contacts.json`), all replayed exactly. Recorders that embed format JSON
  (`Constraints`, `VrcConstraints`, `VrcContacts`, and `Goldens` reading the case files) use the v36 shapes (ADR 0102;
  the two Vrc recorders' edits were not rerun: no SDK project here). PhysBones too (ADR 0049):
  `VrcPhysBones.cs` (88 cases at 60 Hz, 18 at 90 and 30 Hz, `crates/dynamics/tests/unity/vrc_physbones*.json`);
  `tests/vrc_physbone.rs` replays them: within 0.5 mm in 84 of 88 cases at 60 Hz (every version 1.0 case and falloff
  since ADR 0068, fitted to the SDK's per-bone state read by reflection; bones near rest snap onto it, ADR 0069; a collider push slows the velocity by the SDK's friction 0.25 and skips contact at a bone's start, ADR 0070; turns compose down the chain, ADR 0071), the rest
  pinned as bounds (spring 1 keeps f32 rounding; a bone fatter than its inside capsule flips sides on float noise,
  #90). All 18 cases at 90 Hz within 0.2 mm since ADR 0074 (output between steps, step timing; `collider_sway` 1.1 mm at
  one touching contact), 30 Hz exact. Inside capsules keep the tip within capsule radius minus
  bone radius, unclamped (negative puts it on the far side of the core). A bone's collision radius scales with its
  own node's world scale (an endpoint's with its leaf), recorded with scaled bones against unscaled colliders (#90).
- The body pose (#52, ADR 0063, format v22): the exporter writes `Animator.humanScale` and every humanoid clip's
  root-motion settings (`Clip::root`). `civbb_anim::body` has Unity's body pose as recorded (`BodyPose.cs`): centre of
  mass from Unity's mass table (within 0.6 mm; 1.3 mm without upper chest, whose mass then sits 5/6 up the
  chest-to-neck segment), orientation from the upper legs' and arms' midpoints and left-to-right
  vectors (0.33 degrees); `RootMotion` applies the bake/original/loop-pose/offset settings with root motion discarded
  (exact against `RootMotion.cs`'s 516 cases); `BodyRig::place` puts the hips when a layer wrote a body slot, which
  follows the mask's Root part; otherwise the hips stay at rest. Mass positions per bone fitted (ADR 0073: halfway, at
  the joint for hips, head, hands and feet, upper chest 7/12, left upper arm 1/8), anchored to Unity's rest centre of
  mass (`Humanoid::center_of_mass`, exported): hips within 1 mm of Unity's on recorded clips.
- Muscle frames for glTF/VRM humanoids (#53, ADR 0064): `civbb_anim::frames::derive` builds Unity's frames from the
  rest pose (post X along the bone, roll from a fixed avatar axis, pre = a fixed avatar-space turn of the post frame;
  `MuscleFrames.cs` variants, hand geometry included, within 0.05 degrees); the importer derives them when a humanoid
  has none. Derived from the skeleton each export's `Avatar` was built from (`BuildSkeleton.cs`; its thumbs and
  fingers differ from the prefab's rest), every export's frames match within 0.15 degrees, Blackbird's shoulders 1.75
  (ADR 0072).
- Reference renders (#79, ADR 0048): the host project has lilToon 2.4.1 (embedded package), Poiyomi 7.3.050 and
  UTS2 2.0.9 (unpacked into `Assets/`, GUIDs kept), so all 13 exports render with their shaders.
  `Civbb.Exporter.Reference.Render` (`tools/unity-exporter/Editor/Reference.cs`, `tools/unity-batch.sh --graphics`)
  renders a prefab with a `civbb-client rig` hand-off's rig, light and states in play mode, the playable layers
  run as our runtime runs them (SDK proxy clips empty, humanoid only with muscle clips, hips at rest when no playing clip has body curves (ADR 0063),
  descriptor masks applied, shader time pinned to 0, ADR 0062). It logs every state's layers (mixer and clip weights) and muscles (`CIVBB <state>`), and runs the SDK's
  parameter drivers and layer controls through their client hooks (ADR 0056). Not yet part of an
  export or `civbb build --report` (`unity_parity`): #98, Phase 3 (ADR 0075).
- No NDMF / Modular Avatar / VRCFury build before export (ADR 0075, #97, Phase 3): none of the 13 local packages
  uses them (survey on #36).
- Unity CPU baselines (#38, ADR 0081): `Civbb.Exporter.Baseline.Measure` (`tools/unity-exporter/Editor/Baseline.cs`,
  runner `corpus/unity_baseline.py`, `--graphics`) steps 0, 1 and 40 copies in play mode as our bench does, job
  workers off and the Editor confined to `measure`'s core; `PlayerLoop` less the 0-copy frame per copy is Unity's
  CPU per avatar, the director markers its animator. Output `corpus/local/unity-baseline/<unity|aao>/<name>.json`,
  read by `corpus/scorecard.py`'s second table. The SDK's PhysBones, contacts and VRChat constraints are managed
  jobs in Unity (no `[BurstCompile]` in `VRC.Dynamics.dll`), so only the animator is compared like for like.
  AvatarOptimizer 1.9.23 + NDMF 1.15.1 and Av3Emulator 3.5.0 live only in the gitignored host copy
  `corpus/local/unity-export-aao` (`-civbbOptimize`, `-civbbEmulator`; the emulator check is #104).
- VRChat components reach the compiler only through the Unity exporter (ADR 0037); the compiler never parses
  `.unitypackage` or Unity YAML.
- Exporter (ADR 0038): UPM package `tools/unity-exporter` in this repo (not a separate repo), excluded from the
  workspace; README has the batch commands for both host projects.
- Source extensions (ADR 0041, 0042, 0043): `X_*` payloads are the format types' serde JSON with glTF node indices
  (`gltf_import/source.rs`), except `X_avatar` (`{humanoid, viewpoint, muscle_frames, face}`, bones by Unity `HumanBodyBones` name) and per-material
  `X_toon_material`; `extras.active: false` marks inactive nodes; a `null` key tangent is a step.
  Hostile and mapping tests of `X_toon_material` in `tests/unity_material.rs`. Fuzz seeds: `lean-source.glb`
  (native since #124) and `toon-materials.gltf` (every shader family, #71 closed; the latter is
  `pipeline/tests/fixtures/toon-materials.gltf`, also pinned).
- Native extensions (ADRs 0086, 0101, #124): root `CIVBB_avatar`, `CIVBB_state`, `CIVBB_behaviour`
  (`animator`, `clips`), `CIVBB_constraints` (`constraints`), `CIVBB_dynamics`, `CIVBB_contacts`; `CIVBB_node`
  (`active`, `first_person`) on nodes; `CIVBB_materials_toon` (toon model plus `order`) on materials. Each the
  format type's serde JSON plus `"version": 1`, with glTF indices (mesh references are the node carrying the mesh,
  textures glTF textures), mapped by `gltf_import/native.rs`. `civbb_corpus::gltf::to_source_glb` writes them;
  `corpus_round_trips_through_native_extensions` compares everything but textures. VRM, `X_*` and `CIVBB_*` are
  mutually exclusive. Unknown fields fail everywhere (`CIVBB_materials_toon` takes `order` out, then parses `Toon`;
  serde `flatten` would accept unknowns).
- JSON shapes (ADRs 0086 point 3, 0102, format v36): unit enums snake_case strings, data enums `{"type": ...}`
  objects, named fields instead of newtypes and tuples, `None`s omitted, `deny_unknown_fields`; `HumanBone` stays
  camelCase (VRM names); a `null` key tangent is a step. Package metadata (`package.rs`, `cost.rs`) untouched.
- Schemas and spec (ADR 0086, #124): `civbb_pipeline::gltf_import::schemas()` (schemars derives on the format types,
  plus `version`, root `additionalProperties: false`) -> `docs/spec/schema/*.schema.json`; `tests/schema.rs` fails
  when stale (`cargo xtask schema` rewrites) and validates the corpus's `CIVBB_*` JSON (`jsonschema` dev-dep).
  Prose per extension in `docs/spec/` (README: common rules and the caps table).
- Versions and migrations (ADR 0087, #125): `civbb_format::migrate` (`STEPS`: one `Step {extension, from, run}` per
  breaking change on the JSON map; newest version = 1 + the extension's steps; `migrate` checks `version`, runs
  the steps, returns the map without it; `MigrateError` names the extension). The importer's `parse` and the toon
  path (migrate, then take `order`) go through it; the schemas' `version.maximum` is `newest`. Frozen fixtures
  `format/tests/fixtures/<ext>/v<N>.json` plus `host.glb` (lean corpus avatar with actions, a muscle frame and a
  platform entry, `CIVBB_*` stripped; the dynamics fixture has one hand-added chain). `pipeline/tests/
  native_fixtures.rs` imports every version of each with the newest of the others (`CIVBB_node` on the first mesh
  node, toon on every material); `format/tests/migrate.rs` runs a test-only v1 -> v2 -> v3 chain and checks one
  fixture per version. Never edit a fixture; a new version adds a step and `v<N+1>.json`.
- Native toon model (ADRs 0090, 0100, #123, format v35): `Toon` = base colour, shade colour/texture/shift/toony, plus
  optional features `light_clamp` (none: additive ambient), `normal`, `emission`, `matcaps` (list, at most
  `material::MATCAPS` = 2), `rim` (with its ramp), `rim_shade`, `shade` (second band, border), `color_adjust`,
  `outline`. Family tables set a feature where the source has it on; curves on an absent feature's fields do
  nothing. `Material::order` is the offset within the alpha pass, `Material::queue()` the sort key.
  `tests/material_records.rs` pins `civbb_render::material::pack` output (golden for generated content;
  `CIVBB_RECORDS=<parity dir>` ignored test dumps compiled exports and local VRMs to diff two runs).
- Unity dialect 1 (ADR 0085, #114): the `X_*` shapes as format v25 wrote them are now an import dialect, not the
  native format. Frozen fixtures `pipeline/tests/fixtures/unity-dialect-1*.gltf` (generated, every variant of every
  `X_*` part but `X_toon_material`; never regenerate) import to `tests/golden/unity-dialect-1*.json` (re-bless with
  `CIVBB_BLESS=1` when the native model changes, and read the diff). `asset.extras.civbb_unity_dialect`: absent is
  1, newer refused (`UNITY_DIALECT` in `source.rs`). The native model's redesign (ADRs 0085 to 0090) is M1.1:
  #115 to #125. Since v36 the dialect's old serde shapes are rewritten as JSON before parsing
  (`gltf_import/unity_shapes.rs`, ADR 0102); extend it when a native shape changes again.
- Curves (ADR 0039): the format stays Hermite; the exporter will bake weighted tangents, split equal key times and
  mirror position x, Euler and quaternion y/z. No Booth clip uses either (28,693 keys).
- Constraint fields (ADR 0040, 0046, format v10): `Property::Constraint { kind, field }` binds weight, active, source
  weights and freeze of the first constraint of a type on a node; per-island values and frozen placements live in
  `constraint::Scratch`; `Instance::write_constraints` after `write_nodes`. Solve In Local Space, Freeze To World
  (captures the animated placement, kept while inactive) and Rebake Offsets When Unfrozen (per-island offsets) run
  as the SDK does (ADR 0046), including its scale-offset power `n / total weight`.
- Unity ground truth: `tools/unity-truth` runs in batch mode and records JSON into crate test dirs (ADR 0013,
  `tools/unity-truth/README.md`). Muscle space and constraints (44 cases, batch play mode) are verified against it;
  animator goldens are recorded too (`Goldens.cs`, ADR 0065; transform masks and interruption sources recorded, ADR 0066;
  material curves on renderers with differing materials, ADR 0067).
- What an export keeps (#256, ADR 0198): the root's scale (not its position or rotation), no `EditorOnly` subtrees, no disabled components
  that no clip switches on, `extras.hidden` for disabled renderers; every known loss is counted in `asset.extras.civbb_dropped`.
  `ExporterCase.Record` in `tools/unity-truth` exports a generated avatar without the SDK; copy its `exporter.glb` and `exporter.json`
  to `crates/pipeline/tests/unity/`. The 13 local exports are older: only Ostgaroa has a scaled root (1, 1, 1.2), and once it is exported
  again its references need rendering again too (`Reference.cs` keeps the scale now).
- Sub-state machines (#278, ADR 0211): `MachineExport.cs` lists their states flat and writes each used entry and exit as a junction
  (`StateMachine::junctions`), and a machine's behaviours to every state in it. A layer without them has no junctions and exports as before.
  The local exports are older and have them flattened. `Machines.Record` (`tools/unity-truth`) plays controllers written as text.

## Compiler (`civbb-pipeline`)

- Material names (ADR 0311): `gltf_import/unity_material/names.rs` lists each material's Unity names (table `script_names` in
  `family.rs`); those of the materials in `X_scripts` go to the world's `Scripts::names`; start textures are appended to its assets.

- Runtime packages (ADR 0087, #113): `Package::decode_verified` refuses a `Header::format_version` other than
  `FORMAT_VERSION` (`PackageError::FormatVersion`); after a bump, rebuild packages in corpus/local with `civbb build`.

- Decoding (ADR 0188, #250): `cbor::from_slice(bytes, max_len, max_memory)` is our own reader (ciborium only writes) and charges every
  allocation before it is made. `ReadLimits`: root 128 MiB, `max_decoded_bytes` 256 MiB; real avatars need at most 20 MiB (Yumeka).
  It reads only what `to_vec` writes: no indefinite lengths, tags, texts over 1 MiB, or enums with data that are not internally
  tagged. `crates/client/tests/decode.rs` fills every kind of list and measures the heap; its ignored `local` test
  (`CIVBB_PACKAGES=<dir>`) prints what real packages need.
- Audio (ADR 0162, format v37): `Document::audio` = clips + sources, `Action::Audio(AudioAction)`; `CIVBB_audio` and
  `X_audio` read by `gltf_import/audio.rs`. `encode_clips` (`src/audio.rs`) runs between `collapse` and `compress`: WAV
  (`hound`) → 48 kHz (own windowed sinc) → Opus (`ropus`, 64 kbit/s per channel) in the `OpusClip` container. It returns
  its blobs, which `report::compile` adds after `compress_cached`. Failed clips become empty with a warning. `validate`
  checks the document, `civbb_format::audio::check_clips` the clips' bytes.
- glTF input (ADR 0076): `KHR_mesh_quantization` accepted (integer attributes, morph deltas and animation outputs
  through the normalising accessor reader); required Draco or meshopt compression refused with an export hint.
- State table (ADR 0088, 0095, 0096, 0098, #115 to #118, format v29): `civbb_format::state` (`StateTable`, `Entry {name, kind, default, range,
  rest, sync, saved, external}`, `EntryIndex`), `Document::state`. Animator conditions, blend inputs, speed/offset/
  time/mirror inputs, drivers, menu controls (`Option<EntryIndex>`, puppet axes `Vec<Option<_>>`), contact
  receivers and chain outputs (`Chain::outputs`, one per grabbed/posed/angle/stretch/squish; dialect 1's prefix
  resolves `<prefix>_IsGrabbed` etc.) reference entries; the animator has no parameter table and `Expressions` only the menu. The Unity
  importer lowers dialect 1 in `gltf_import/unity_state.rs` (animator parameters in order, then expression-only ones;
  expression default starts, animator default is `rest`; unknown names `None`); `civbb_corpus::gltf` raises entries
  back to dialect 1. Validation checks every reference and unique names. Sync encoding (ADR 0098, #118, format v29):
  `Entry::range` (`Range::Int {min, max}`, `Range::Float {min, max, bits 2..=16}`), `Entry::sync_bits` (bool 1,
  trigger 0 and never synced, ranged int ceil(log2(span + 1)), ranged float `bits`, unranged 32), `encode`/`decode`
  (floats on `2^bits - 2` steps, midpoint exact); one budget `Caps::synced_bits` 1,024. Lowered expression
  parameters get their range by the expression's type (ADR 0193): Int 0..255, Float -1..1 in 8 bits (Int -1..1 on an int), Bool 0..1 on a
  float or int; a float with `Range::Int` holds whole numbers and steps on remote avatars. VRM weights Float 0..1 8 bits. Platform values (ADR 0096): `state::Platform`, entries named `platform/...`
  (VRChat's names via `vrchat_name`, renamed by the importer, raised back by the corpus writer and the parity
  hand-off), never synced/saved/external and written by no content (validated; the importer drops driver writes).
- Curve targets (ADRs 0089, 0099, #119, #120, format v31): `animator::Target` is `Node {node, property}`
  (`Translation`, `Rotation`, `EulerRotation {axis, order}` in radians, `EulerOrder::Zxy` only, `Scale`, `Active`),
  `Mesh {mesh, property}` (`Visible`, `Weight(shape)` 0..1, `Material {field: MaterialField, component, srgb}`,
  `MaterialSlot`), `Humanoid(Muscle {bone, axis} | Body)`, `Entry`, `Constraint {constraint, field}`; avatar mask
  `transforms` are node indices. The Unity importer converts units (degrees, 0..100, smoothness to roughness, V-up
  offsets to stored ones per clip) and maps material names per shader family (`unity_material::curve_field`,
  `Importer::families`); components of an animated material field that no clip animates are baked into the
  renderer's materials (`unity_clip/material.rs`, ADR 0099). The corpus writer raises units back and refuses
  material curves. Dialect 1's path bindings are resolved in `gltf_import/unity_clip.rs` (path to node,
  the node's mesh, shape by name, entry by name or VRChat built-in name, first constraint of the type on the node;
  what resolves to nothing is dropped with one `X_animator: N curves dropped: <reason>` warning per reason); the
  corpus writer raises targets back to paths. Prune, merge and atlas remap targets through `renumber::Renumber`
  (curves on removed elements go). Merge no longer needs its path rules (a mesh's path its own, curves naming shapes
  of another mesh). `civbb_anim::bind` checks only what indices cannot say (float entries, muscle frames, material
  fields, slot keys, constraint sources).
- Actions and unwritten rules (ADR 0085 point 4, #121, format v32): `State::unwritten` is `Unwritten::Hold | Rest`
  (Write Defaults off / on; a state without a motion still writes nothing), `State::actions` are `Action::Entries
  {owner_only, ops: Vec<EntryOp>}` (set, add, random, copy), `PoseSource(Vec<(PosePart, PoseSource)>)`,
  `LayerWeight`, `GroupWeight`, `Locomotion`; the layer mask is `animator::Mask`. Dialect 1's `write_defaults` and
  `behaviours` are rewritten by `unity_state::lower_states` (forked `XBehaviour`) before parsing; the corpus writer
  raises them back (`raise_states`). Runtime: `civbb_anim::action` (was `behaviour`), `Instance::pose_sources`.
- Document root (ADR 0085 points 5 and 6, #122, format v34): `civbb_format::Document` holds the shared parts
  (nodes, meshes, materials, textures, state, animator, clips, dynamics, contacts, constraints) and `role: Role`;
  `Role::Avatar(Avatar {humanoid, viewpoint, face, expressions, meta})` (viewpoint left `Humanoid`). Access with
  `doc.avatar()` / `avatar_mut()` / `item()` / `world()` (`Option`); `Role::World(World { rules, stations, spawn, scripts })` (`world.rs`,
  ADRs 0270, 0271: `Rules::{flight, eye_height}`, off and unset by default; `Station { seat, exit, seated }` by node;
  unknown fields refused; checked in `validate/world.rs`, 256 stations; `scripts: Option<Scripts { module: BlobId }>`, the
  compiled scripts, ADR 0281, left out when absent, with `assets` and `objects`, what they may name, ADR 0294, 4096 and 16
  values each; `names`, ADR 0311, at most 16 x 4096); `Package::with_document`
  sets the content kind from the role, `Package::document` decodes and refuses another role than the manifest's kind. Avatar-role checks in `validate/avatar.rs`.
  `HumanBone` is VRM 1.0's set (thumb metacarpal, proximal, distal), serialised camelCase (`leftThumbMetacarpal`);
  Unity names map by `civbb_anim::muscle::unity_bone(_name)` (Unity's thumb proximal is the metacarpal): X_avatar
  (forked `XMuscleFrame`), VRM 0.x, the corpus writer and the Unity recordings in anim tests. VRM 1.0 parses as is.
- Items (ADRs 0217, 0219, #296): `Role::Item(Item {grip: Grip {position, rotation}})`, `Document::item()`, `ContentKind::Item`; the grip
  is the right wrist in the item's space (axes in `Grip`'s doc), `Grip::left` the mirror for the left hand. Limits by kind:
  `Caps::of(kind)`, `ReadLimits::of(kind)`, texture sides half an avatar's. `Package::peek(head) -> (id, kind)` needs the first
  `package::MAX_HEAD` bytes, refuses other format versions and verifies nothing. `civbb build <model.glb> --item <settings.toml>`
  (`crates/pipeline/src/item.rs`: name, `[grip]` wrist, fingers, back); a model with a humanoid is refused. Client:
  `package::load_item`; `load_avatar` refuses items and the hub too. `Item::wear: Option<Wear {part, position, rotation, width}>` (ADR 0225,
  settings `[wear]`: on, at, width, up, front): the point and width of the body part it fits, in the item's space; its doc says which
  point and width each `item::Part` has. `Item::effects: Option<Effects>` (ADR 0255, settings `[effects]`: shares 0 to 1 of the
  client's caps, `waves` 1 to 10) with `image: Option<item::Image>` (ADR 0257, `[effects.image]`: `file`, a square PNG/JPEG beside the settings,
  read by `item::item` through `dir_resolver`; atlas keeps it as its own texture). Examples: `civbb_corpus::items`. Test: `crates/pipeline/tests/item.rs`.
- Worlds (ADR 0284, #343): `civbb build <model.glb> --world <settings.toml>` (`crates/pipeline/src/world.rs`: name, `scripts`
  module file, `spawn` node, `[rules]` flight and eye_height, `[[stations]]`). Nodes keep their numbers (not pruned; `Imported.numbering`
  says where the import could not), meshes are not merged, the module's blob survives atlas and compress. Test:
  `crates/pipeline/tests/world.rs`.
- Importer layout (health check): `gltf_import.rs` (entry, parsing, URI resolver, buffers, hierarchy) with
  `gltf_import/{material,mesh,animation,source,unity_clip,unity_material,unity_state}.rs` and `vrm.rs` (entry, humanoid, node constraints,
  first person) with `vrm/{springs,mtoon,expressions,meta}.rs`. vrm keeps its own `qmul`/`rotate`/`from_to` (core's
  round differently); the rest of its math is `civbb_core::math`. Validation (`civbb_format::validate`) checks one
  avatar part per method, animator checks in `validate/animator.rs`; PhysBone collider radius and height must be
  finite. Buffers without a URI borrow the GLB chunk; animation outputs and VRM springs check the caps before they take memory
  (`tests/source_memory.rs`). A renamed sibling never takes a name another sibling has in the file (#255).
- Tangents (ADR 0186): `gltf_import/tangents.rs`, last in the import: MikkTSpace (`bevy_mikktspace`) for submeshes with a normal
  map, only for vertices without a tangent, splitting vertices. MToon 0.x shift and toony are stored as 1.0's
  (`material::mtoon0_shade`), curves included; its main tiling applies to every texture but the matcap.
  `KHR_texture_transform` (no rotation, a warning) and `KHR_materials_emissive_strength` are read on every slot.
- MToon 0.x (ADR 0196, #266): imported as its shader shows it, not as UniVRM migrates it. `_RimColor` and `_EmissionColor` are linear as
  saved (`bound_hdr` holds what a curve makes of them). The outline width is R: `width_from_red` adds a grey copy where R and G differ.
  `mtoon0_losses` reports UV animation, rim and shading grade textures; `moved_alone` what an animated `_MainTex_ST` leaves behind (MToon's
  and lilToon's other textures). It moves the shaded side where that takes the base texture (`Toon::shade_follows_base`: same texture index
  and UV set, `material::set`); one with its own tiling (UTS2's `_1st_ShadeMap` without `_Use_BaseAs1st`) gets a second entry of the image (`own_shades`, ADR 0224,
  `tests/main_tiling.rs`); another image stays behind on MToon and lilToon (ADR 0227). Shift and toony
  curves get each other's keys (`aligned`). Tangents are also made for normal maps that slot curves swap in. Light on the rim and outline, rim lift, light
  colour attenuation, ambient light by direction and 1.0's rim and shading shift textures are reported (`mtoon0_losses`, `mtoon1_losses`,
  ADR 0202). lilToon's width mask and UTS2's go through `width_from_red` too. lilToon's width mask and `_ShadowColorTex`
  are on the main tiling, `_BumpMap` and `_MatCapBlendMask` on their own over it (`over_main`, #288). UTS2's `_OUTLINE_POS`
  doubles the width; its direction is reported. UTS2 without a `_1st_ShadeMap` shades in the flat `_1st_ShadeColor`
  (`shade_tex` `None`), unless `_Use_BaseAs1st` is on;
  its second shade is the main texture times a tint, any other map reported (`uts2_second_losses`, ADR 0232). V scale and offset curves get each other's keys. Images whose texels
  the importer reads go through `gltf_import/material.rs::texels` (64 MiB decoded, checked from the header). 1.0's
  `matcapFactor` is the matcap's colour.
- Dimmed avatars and emission switches (ADR 0272, #110): `LightClamp::accents` lights rim, matcap and outline (lilToon's
  `_*EnableLighting`); `_UseEmission` curves drive `Emission::strength`, and `Importer::switched` keeps the emission of materials saved with it off; both of lilToon's matcaps are read.
- Emission curves (ADR 0203, #239): `unity_clip/hdr.rs` multiplies them by the factors in `Emitted` (colour, weight = Poiyomi strength or
  lilToon alpha, tint = lilToon's blend). They stay sRGB-encoded while the weight never changes, else they are linear
  with extra keys. A component no clip animates is 0, lilToon's alpha too (`tests/unity/emission.json`).
- Moving materials (ADR 0260): lilToon `_ScrollRotate` (xy; turning reported) of main (and what sits on its coordinates),
  outline and emission textures, `_EmissionBlink` and, without Lite, `_EmissionGradTex` as `Emission::gradient`; Poiyomi
  `_MainTexPan` and `_EmissionMapPan`. A scroll in Unity's V is negated. A baked map and mask that scroll apart stay still.
- Textures made at import (ADRs 0212, 0214): lilToon's emission map times its alpha and `_EmissionBlendMask` (`Importer::masked`; other
  coordinates, blend modes other than add: reported). `_EmissionMap_UVMode` takes the second UV set, the other modes and the second
  emission are reported (`liltoon_losses`, #288), and a mask beside a tiled main texture (an uploaded lilToon may tile it too).
- lilToon Lite (ADR 0227): `lite_as_full` makes what Lite does not read neutral, then the full shader's code maps it. Its emission is
  colour times map; its second shadow and `_TriMask` are reported.
- lilToon's `_ShadowColorTex` (ADR 0232) is the shadow without `_Color`. Its alpha mixes the lit colour in: where it varies, one texture
  of it and the main texture times `_Color` (`liltoon_shadow_tex`); where it is 0, the shadow follows the main texture.
  Reported (#320): shadow textures as a lookup table (`_ShadowColorType` 1, not drawn), the full shader's second texture and a
  third shadow.
- Shade under clips on `_Color` and `_ShadowColor` (ADR 0241, `unity_clip/shade.rs`): where every toon material of a renderer has
  the lit colour in its shade (`Importer::shaded`: lilToon, Poiyomi, Toon Standard, TSF, unknown), `ShadeColor` curves are made
  with the first one's factor; linear if both colours are animated. A mixed shadow texture, or a material with a shade of its own
  beside one that follows, stays as saved and is reported.
- Standard without `_EMISSION` takes no emission curves; beside a material that
  does, or swapped in by a slot curve there, it gets a black emission texture (`keep_dark`).
- Per-avatar report (ADR 0032): `civbb build <src> --key <k> --report r.json [--measure]` writes `r.json` and `r.md`:
  stats after import and after each stage (`civbb_pipeline::compile` runs them), package size, and with
  `--measure` the output of `civbb-client measure` (run as a process from next to `civbb`; release only): `bench`
  on one worker and the viewer's frames on an offscreen target (`Renderer::headless`), GPU null without a device.
  Golden for lean counts: `crates/pipeline/tests/golden/report-lean.json` (`CIVBB_BLESS=1` rewrites it). All 31
  files in corpus/local build with measured reports (summary on #34): e.g. Yumeka draws 23 to 7, 563 shapes to 0,
  7.6 µs CPU and 17.9 µs GPU per avatar; HAOLAN textures 19.0 to 3.3 MB, 33.5 µs GPU. `measure` pins its one
  worker to the fastest core class's highest logical CPU (Windows only, ADR 0080, `client/src/affinity.rs`) and
  reports it as `cpu.pinned` (null: unpinned); two pinned runs agree within 10 % (`#[ignore]`d test in
  `client/tests/measure.rs`, Yumeka 185/180 µs on CPU 11).
- Compiler stages in `civbb-pipeline`, run by `civbb build` between import and packaging, each proven
  behaviour-identical by tests that step islands before and after:
  - Order in `civbb build`: `prune`, `atlas`, `merge`, `lod`, `collapse`, `compress`.
  - `prune` (ADR 0026): zero-weight skin joints, unreferenced nodes (ancestors and chain descendants kept) and
    shapes nothing drives (clips, face binds, Unified Expressions and ARKit names, non-zero rest weight).
  - `merge` (ADR 0027): meshes under the same `Active`-animated nodes (same first-person mode and UV sets; missing tangents become `NO_TANGENT`)
    become one skinned mesh, rigid ones skinned to their node; same-material opaque/cutout submeshes join. Meshes
    with renderer or material curves, blended submeshes, shared nodes or colliding shape names stay apart. Draws per
    copy: Yumeka 23 to 7 (20 skinned meshes to 1), AliciaSolid 20 to 13, HAOLAN 15 to 9. Bloated only loses one
    mesh: every outfit and prop has its own toggle.
  - `atlas` (ADRs 0029, 0035): materials with the same model and UV slots share an atlas (16-texel gutters that
    wrap the texture, 16-texel aligned so mips 0 to 4 match, shelf packed within the platform cap, best-compressed
    PNG); whole-tile UV offsets are shifted back; animated materials,
    UV1, `_ST` tiling, tile-crossing triangles and textures used elsewhere are left alone. Materials then equal
    become one so `merge` joins their draws. AliciaSolid: textures 7 to 3, materials 12 to 10, draws 13 to 12.
  - `lod` (ADR 0031, format v8): up to three levels per mesh from meshoptimizer (`meshopt` 0.7), aiming at 1/2,
    1/4, 1/8 of the triangles with error caps 0.5/1.5/4 % of the mesh extent, kept only at <= 80 % of the level
    above. A level is an index list over a vertex prefix (vertices reordered), so it skins and applies shapes to
    fewer vertices; skin anchor and shape motion are simplification attributes, submesh borders locked
    (`LockBorder`). Non-manifold edges (3+ faces) may open. AliciaSolid 31.8k, 16.4k, 9.2k, 7.8k triangles;
    HAOLAN 146k to 21k. `Mesh::level(n)` gives a level as a mesh. Runtime switching is #63 (Phase 1). Each level's target is capped at
    the level above's indices (a meshoptimizer precondition); the chain ends at a repeated empty level or a
    non-finite error (hostile input, `tests/lod.rs`). The `compile` fuzz target runs import and every stage but
    `compress` and requires a valid result.
  - `compress` (ADRs 0029, 0035): every texture to KTX2 with `basisu_c_sys` (C++ Basis Universal, bindgen needs
    libclang): the first of UASTC, XUASTC 90, XUASTC 75 no larger than the source blob, else the smallest (JPEG
    sources grow). Mips from `civbb_core::mips` (the renderer uses the same for RGBA8), single-threaded per texture
    (reproducible). Encodes in flight share 4096 x 4096 texels (ADR 0328, `budget.rs`), largest first, at most 4;
    one over half of that runs on all threads (same bytes). Peak about one 4096 encode: 4 to 7 GB on
    avatar textures (Inuinu 4.3 GiB, Taro at least 6.2), 9 GB on noise; decode, resize and atlas are outside (#400). Sides capped at 4096 desktop / 2048 Quest. Booth avatars 0.80 to 1.00x their source texture bytes; HAOLAN builds in ~90 s.
  - Build log (#128): `import seconds` (stderr) and `stage seconds` per stage. `compress` is nearly all of a build
    (Yumeka 271.25 of 272 s; every other stage under 0.1 s). `--texture-cache <dir>` (ADR 0097,
    `compress_cached`) keys each encoded texture by source hash, format, colour space, cap, the source text of
    `texture.rs` and `core/src/mips.rs` and `texture::ENCODING_DEPENDENCIES` (checked against Cargo.lock);
    packages are byte-identical with or without it. `tools/parity.sh` uses `corpus/local/texture-cache`.
  - `collapse` (ADRs 0028, 0185): plain bool toggle layers (two constant clips, zero-duration transitions) become one
    layer per group: a Write Defaults on direct tree of 1D trees weighted by `civbb/One`, after a `Hold` layer (empty clip) when
    the toggles had it off.
    Bloated 48 layers to 1, animator update 2.34 to 2.08 µs. Direct and 1D blend weights no longer allocate.

## Parity

- Against Unity, `parity` starts our avatar at the reference's own start values (`rig.json`, which our `rig` wrote with the rules of its
  day) and names in `parity.log` each that differs from ours (#269: Cokoro's `07_monitor`, default 0.5 of an Int, 1 there and 0 here).
- Inuinu's and Blackbird's references are of 2026-12-28 with FX's default mask, rendered in `corpus/local/unity-nosdk` (no SDK, so no PhysBones; the old ones
  are in `unity-ref/before-mask`, #333): no red state in Inuinu, 5 of 17 in Blackbird (3 its wings: score those against `before-mask`, where its PhysBones ran: at most 0.083, none red, #107). Blackbird_Quest's is older than the mask (ADR 0262)
  and can't be made anew without the SDK's shader: its red moving states are no regression.
- FLIP parity (ADR 0033): `civbb-client parity <reference> <test> --key <k>.pub [--images <dir>]` renders both avatars
  with the reference's rig (640x640, front/left/back/right framed from the bind-pose bounds) in every state
  (`civbb_client::parity::states`: rest, then each state entry set away from its start in turn, 60 frames each so
  states settle, ADR 0055; the stage tests call it too), reads
  pixels back (`Renderer::read_last`) and scores each view with FLIP (`flip-rs`, checked against NVIDIA's
  `flip-evaluator`) over the avatar's pixels: mean, p99, traffic light (green mean <= 0.02 and p99 <= 0.2, red
  mean > 0.1 or p99 > 0.5). `civbb build --report --measure` compares the compiled package with the import before
  any stage and adds `parity` to the report plus `r.parity/*.png`. The rig frames the rest pose's world-space
  vertices of shown meshes (`parity::rest_bounds`, ADR 0036). Untextured corpus/local files score exactly 0;
  textured ones are green 13 of 16 since ADR 0035 (AliciaSolid 0.025, Avocado 0.026, AlphaBlendModeTest 0.045
  accepted yellow). lean and bloated are green in every state (`crates/pipeline/tests/parity.rs`).
- Unity as the reference (ADR 0048): `civbb build --unstaged` packages the import, `civbb-client rig <pkg>` writes
  the hand-off (`parity::Handoff`: rig, light, dt, parameters, states), the exporter renders `<state>-<view>.png`,
  and `civbb-client parity <dir> <pkg>` scores against them (`"reference": "unity"`), stepping through the stored
  hand-off's states, the ones Unity rendered (ADR 0095). After #82, #86/#85, #87 and
  #88 (2026-11-20) rest means (front) run 0.06 (Inuinu) to 0.23 (Cokoro Quest); worst toggled states 0.12 to 0.37
  (Tessakuchan). Bone radii in world units (#90) took HAOLAN to 0.054 front, worst 0.072; `[HDR]` colours as saved and the reference at
  shader time 0 (#91) Cokoro to 0.109, Ostgaroa to 0.134. Fitted mass positions (ADR 0073, run `m96`) undid the
  #52 rest regression: rest means (front) Cokoro 0.110, Tessakuchan 0.102, Yumeka 0.139, Inuinu 0.065. Remaining:
  silhouette edges. Tables on #82, #86, #85, #87.
  `corpus/local/unity-ref/all.sh <name>` rescores all, re-renders those whose hand-off changed, rescores.
  Those numbers score the uncompiled import. Since the health check, parity skips parameters named
  `civbb/...` (`COMPILER_PARAMETER_PREFIX`), so compiled packages score against Unity too; `python
  corpus/scorecard.py` (committed) gives per export the CPU and GPU µs before and after compiling and the compiled
  package's Unity FLIP (ADR 0078, M0.11), measuring pinned to a P-core. Run 2026-11-24 (table in the health check
  report and on #101): compiled against Unity rest means 0.057 (HAOLAN_PC) to 0.194 (Cokoro_Quest), worst states
  up to 0.487, none green; GPU per avatar down where draws or shapes go (Yumeka 59.9 to 33.6 µs), CPU unchanged
  (Yumeka 191 to 186 µs). Rerun with ADR 0080's pinning: Blackbird 22.8 to 21.4 µs (#102 closed, not reproduced);
  its second table puts the compiled CPU next to Unity's and Unity + AvatarOptimizer's at 1 and 40 copies (ADR 0082:
  animator 3.0 to 42 times cheaper compiled).
- Against Unity (#101, ADR 0083): each view's score also splits into `interior` (covered in both images, more than
  1 px from either edge) and `silhouette` (`ViewScore`, report keys added, version kept), and a Unity reference is
  lit with `UNITY_THRESHOLDS` (green mean <= 0.06 and p99 <= 0.25, red mean > 0.12 or p99 > 0.9; the report's
  `thresholds` say which). Rest means after #101, #105, #106, #108: 0.027 (Inuinu) to 0.107 (Yumeka, worst view
  0.1197); green Inuinu, Blackbird, HAOLAN_Quest, Blackbird_Quest, Megumi, the other 8 yellow, none red (table in
  ADR 0084, the gate passed). Pose states (#109) and Cokoro's material toggles (#110) are
  red after rest. Bone-by-bone rest comparison: `Reference.Render -civbbBones <file>` (Unity, our handedness).

## Renderer and viewer

- Driven runs (ADR 0312, `client/src/view/drive.rs`): `view::drive` runs the viewer on `frame::Fixed { step, seed }`, offscreen or in a window that ignores input; `each` gets a `Stage`
  (runtime, walk, view, `Happened`, offscreen picture) before the first frame and after every one. Loads are shown in the order asked, no gamepad; network, voice and hub stay on the wall clock.
  Scripts are waited for, 120 s at most, or what is left of a scenario's `real_limit`: the host's time limits don't count there (fuel does), and a missed answer ends the run with an error.
  `Stage::shoot` draws the last frame's snapshot again from other cameras (`gpu/shoot.rs`), with a mask of island, mesh and
  material per pixel if asked; those cameras see the player with its head and no UI or effects, so a driven run always extracts
  the entries a mirror needs.
  Keys, mouse and focus go through `view::Happened` (`view/input.rs`), the window's handler included: what a new key does goes into `Viewer::happens`, not `window_event`.
- Object mask (ADR 0314, `render/src/forward/marks.rs`): `Forward::mark` draws the frame's draws once more into `R32_UINT`, each pixel
  its draw's number plus one. Alpha cutoff and fading are honoured, a blended material marks from alpha 0.5, an outline marks its mesh,
  a mirror's surface nothing (what is behind it instead). One view only; the pass is made by whoever asks. Offscreen only.
- `view --show-keys` (`client/src/keys.rs`): the last ten presses of keys, mouse and pad with a clock in the top left corner, and each on stderr; for videos of checks by hand. Off otherwise, and in a headset.
- A tangent of `[0, 0, 0, 1]` means none: the normal map is left out there, and where the tangent lies along the normal (ADR 0186).
  Test helpers of `render/tests/draw.rs`: `tests/common/mod.rs`.
- Node scale (#253, ADR 0189): drawing uses `Island::matrix`/`place` (`math::world_matrices`, filled only while `evenly_scaled` is
  false), IK, constraints and contacts use `Pose`, chains see the drawn places (ADR 0192); `Island::world` positions come from the matrices then. The importer's `scale.rs`
  winds triangles, flips tangent handedness and corrects rigid normals for the rest pose, by the mesh node's determinant or the
  skin's `skeleton` (Unity's root bone). Format meshes are therefore wound as drawn, not as glTF has them: generated documents
  with mirrored nodes go through `to_source_glb` and `import`. `civbb_corpus::scales::add` has such parts. `Scales.cs`
  (unity-truth, needs `--graphics`) records how Unity draws them; `pipeline/tests/scale.rs` replays it.
- Toon outlines (ADR 0034): inverted hulls, a second indirect draw per outlined toon submesh (`Shader::Outline`,
  front faces culled), width in metres of the avatar as built, so times `Draw::scale` (the island's scale; ADR 0325; a draw
  record is five words), times the width texture's G channel sampled in the vertex shader, unlit
  outline colour times the outline texture. Material records are 176 words (toon: light model and bounds, matcap blend, tint and mask, rim
  shade, shadow bands, rim ramp, tone correction; ADRs 0050 to 0054, 0057, 0058). Matcaps add, multiply or replace
  (Poiyomi: towards the matcap lit as the colour is), each with an unlit emission weight; a toon has up to two
  (`Toon::matcaps`, ADR 0090). Slots scroll by `View::time` (seconds, the eye's `w`; the viewer's is the sum of its frame steps,
  0 in parity), and toon emission has a gradient and a blink over it (ADR 0260). A mesh without UV1 reads UV0 there, as Unity does (`scene.rs`).
- The viewer's title and `--frames` summary report draws and skinned meshes of the last frame. KTX2 textures are
  checked (header, level index, one 2D image) and transcoded to BC7 by the pure-Rust `basisu` crate (ETC1S, UASTC
  and XUASTC); the renderer uploads BC7 levels and device selection requires BC textures. RGBA8 textures get CPU
  mips (`civbb_core::mips`), no GPU blits. Fuzz target `ktx2_transcode`. The client unpacks a package's textures
  in parallel and keeps the transcoded ones on disk (ADR 0252, `client/src/unpacked.rs`): within
  `MAX_TEXTURE_BYTES`, planned from the headers (`civbb_texture::plan`), largest blob first, on a pool of a quarter
  of the logical cores beside the package's I/O thread; with a cache folder one lz4 file per KTX2 blob in
  `<cache>/unpacked`, written after the avatar is handed over. Raise `UNPACKER` when transcoding gives other texels.
  `read`, `read_named` (parity, `measure`) and items use no cache.
- `civbb-render` (ADRs 0021 to 0023, 0163): `Context` (Vulkan 1.3, validation in debug builds, device selection, one
  queue, gpu-allocator, buffers by device address, bindless and multi-draw-indirect features), `Renderer` (FIFO
  sRGB swapchain with resize, two frames in flight, GPU timestamps `gpu_ms`, `blocked_ms`), `Graph` (colour and
  depth attachments, pooled transient images, buffer resources, sync2 barriers, dynamic rendering), `Scene`
  (shared rest-vertex, attribute, delta, index and skinned buffers, one material buffer, 4096-slot (the last for the UI) bindless
  textures), `skin` (compute skinning, sparse blendshapes via fixed-point atomics), `Forward` (twelve pipelines:
  PBR, Toon, Unlit x blend x culling; draws batched into runs, one indirect multi-draw per run, vertices pulled by
  address; a blended run writes depth if its material says so, ADR 0274). Shaders are Slang in `crates/render/shaders/` (`skin`, `mesh`), compiled by `cargo xtask shaders`
  (Vulkan SDK 1.4.363.0 at `C:/VulkanSDK/1.4.363.0`) to committed SPIR-V; `ci` fails on a stale one.
- MSAA and multiview (#60, ADR 0120): `forward::Output { color, samples, views }` fixes both per `Forward`; with
  samples > 1 the forward pass draws into transient multisampled colour and depth and resolves into the target
  (`Pass::resolve`, not stored); with views > 1 its pipelines carry the view mask (`Pass::views`), the target has
  one layer per view (`Graph::import_layers`, `ImageDesc::layers`, array views from `create_image`), the view
  buffer one record per view, picked by `SV_ViewID` and passed to fragments as a flat `view` varying. Device
  selection requires `multiview`. `Context::samples(n)`. Viewer `--msaa N` (default 4, `view::MSAA`; `measure` 4),
  parity 1 (Unity's references have none). 100 bloated, release, 1280x720 window: GPU 0.595 ms at 1x, 0.666 at 4x.
  A draw's record holds how much of it is left out (`Draw::faded`, from `Island::faded`; ADR 0248): the shader discards that part of the
  pixels by a fixed noise; 0 draws as before, an island at 1 isn't drawn.
  No alpha to coverage; the overlay is single-sampled (multiview since #170). Tests: `draw.rs` (980 lines: split it before
  adding more) `msaa_resolves_...`, `multiview_draws_...` (each layer equals its view drawn alone, 1x and 4x).
- Culling (ADR 0077, #99): `civbb_client::cull` bounds each mesh instance by per-joint bind-space spheres moved by
  the frame's skinning matrices (padded for blendshapes) and drops instances outside the view frustum before
  skinning and drawing. The GPU culling pass with hierarchical Z is Phase 2 (#59).
- Viewer (ADR 0024): `civbb-client view [<pkg>... --key <key>.pub | --avatar lean|bloated] [--copies N] [--frames F]
  [--warmup W] [--lod L]`; N copies of each package; packages load on the I/O pool while frames run and spawn when
  done (#134, ADR 0104), the first one frames the camera and the grid; a failed load ends the viewer with its error.
  The title shows triangles per copy (all packages); `--frames` summarises the F frames after a 60-frame warm-up that
  starts once every load is done (ADR 0032).
  glTF/VRM go through `civbb build` first (client may not depend on pipeline). AliciaSolid renders textured and
  toon-shaded. Debug builds are ~30x slower on the CPU (validation).
- Pipelined frames (#133, ADR 0103 point 5): the schedule's `Extract` step (`civbb_client::extract`,
  `Runtime::extract_to_snapshot`) copies each island's origin, skinning matrices (`None` for inactive meshes), shape
  weights, animated materials and submesh slots plus the `Camera` resource into the `Snapshot` resource. The viewer
  swaps it with a free one and hands it to `render_thread::RenderThread` (owns `Renderer` + `Gpu`; culling, material
  packing, draw lists and recording happen there via `gpu::draw`); two snapshots circulate, so simulation is one
  frame ahead at most. Window and event loop stay on main; resizes go through the thread's channel; a render-thread
  panic is re-raised on main. Headless `measure` runs pipelined too: its "viewer CPU per frame" is now the busier
  thread per frame and "systems" includes extract. Parity draws synchronously (extract, then `draw`, same thread).
  Release, reference PC, 100 bloated, vsync: serial before 2.13 ms CPU (systems 1.19 ms); pipelined 1.57 to 1.89 ms
  (simulation 1.57 to 1.82 ms with extract ~0.4 ms of it, render thread 0.69 to 0.80 ms), GPU ~0.7 ms. Since #137
  the runtime's extract is one job per island on the `Workers` pool (the plain `Snapshot::extract`
  parity uses stays serial, both through `IslandSnapshot::fill`; `System::Extract` counts once per island): extract
  wall 0.35 to 0.12 ms (0.40 ms summed CPU; the gap to ~0.03 ms is #140), simulation 1.69 to 1.52 ms.
- GPU resources by island (#134, #138, ADRs 0104, 0163, `civbb_client::gpu`): each `IslandSnapshot` carries its key
  (entity bits) and package handle; `Gpu::sync` (start of `draw`) uploads a package on first sight (meshes, textures,
  shared materials, bounds) and gives each new key an instance (skinned meshes, own material records). Instances and
  uploads the snapshot lacks go to `Built::retired` with `Renderer::submitted()` and are freed once
  `Renderer::finished()` (fences, no wait) reaches it; a joining island first waits for the frames in flight if anything
  is retired, so it reuses that room. `Scene` buffers are `pool::Pool`s (first fit, merged on free; `remove_mesh`,
  `remove_material`, `remove_texture`, `SkinnedMesh::destroy(ctx, scene)`); a full one moves to max(2x old, need) by a
  GPU copy (`Scene::reserve`, `take_outgrown`; `Forward::reserve` for draws), the skinned one without a copy. The first
  snapshot sizes the scene exactly (parity allocates as before). Buffers shrink only after a refusal. No VRAM budget (#228); `Package`
  keeps its texels in RAM. Tests: `gpu::tests::churn_...`, `growing_...`. A skipped frame clears every
  `Instance::packed`, so the next one writes all animated material records again (#229, `a_skipped_frame_...`).

- What does not fit (#246, ADR 0180): `Error::Memory` = no room, nothing broken (failed allocation, Vulkan's out-of-memory
  results, no texture slot); what returns it has taken nothing. `Gpu::sync` then leaves the island out (`Built::refused`:
  `Package` or `Island`, while the snapshots have it), and `Scene::trim` gives the grown room back (`Built::slack` retries it).
  `Context::limit_memory` simulates a full card, `Context::memory` counts bytes. Still fatal: memory the frame itself needs
  (#228). Residency is in `gpu.rs`, uploads and instances in `gpu/upload.rs`, drawing in `gpu/draw.rs`. A load that panics is an `Err` (`package::spawn`).
- Errors on the render thread (#247): the failing frame's snapshot comes back with the error, later frames are skipped, and the
  thread ends only with `RenderThread::end` or drop, so an XR session goes before the device. `Gpu::new` cannot fail; pipelines
  are made with the first snapshot. `Renderer::external` is made before the session and told its targets by `retarget`.
  `Viewer::rest`: after two skipped frames in a row (minimised) the window loop runs at `net::INTERVAL`; XR does not use it.
  `eye_views` projects with `NEAR * stage.scale`: near plane and submitted depth are in the user's metres. `morph` dispatches
  rows of 65,535 groups (`ROW` in `skin.rs` and `skin.slang`).
- XR (#162, ADR 0122): `civbb_render::Create` (instance from an info, an optional required physical device, device
  from an info; `Direct` is `Context::new`'s path) and `Context::create(validation, window, creator)`; `Context::entry`;
  `Error::Create`. `civbb-xr` (engine crate, `openxr` 0.22 `loaded`: `CIVBB_OPENXR_LOADER` path, else the system
  search): `Xr::new` (instance with XR_KHR_vulkan_enable2, HMD system, `views`, `blend`, `vulkan` min/max as
  `VK_MAKE_API_VERSION`), `create_vulkan_instance`/`vulkan_physical_device`/`create_vulkan_device` in raw handles.
  Client `xr/runtime.rs`: `ByRuntime` (implements `Create`; keeps the loader's `vkGetInstanceProcAddr`).
- Stereo frames (#163, ADR 0123): `Session::new(..) -> (Session, Frames)`: `Session` on the simulation thread
  (`poll`: begins on READY, `Status::Stopping` on STOPPING for the caller to settle and `end`, `Status::Exit` on
  EXITING/LOSS_PENDING; `wait`, `request_exit`), `Frames` on the render thread (`begin`, `views(time)` = `None`
  without a valid orientation, `acquire` = colour and depth image indices, `release`, `end(time, views)`; one colour
  swapchain of 2 layers, usage colour attachment + transfer dst, size = largest recommended; stage space else local;
  no per-eye fallback). `civbb_render::Renderer::external(ctx, format, w, h)` + `frame_into(External { image,
  view, layers, last })`; `View::eye(pos, rot, fov [l, r, u, d], near)` (asymmetric, reverse Z);
  `Context::read_image(image, w, h, layers)`; `Error::Target`. Client: `render_thread::Present` (`Own` = `gpu::draw`;
  `xr::Headset`), `RenderThread::draw(snapshot, pace)`; `gpu::draw_views(.., views, into)` (multiview with
  `Gpu::new(renderer, msaa, views)`, culled by the union of the eyes' frusta, LOD from their midpoint, the overlay
  only on the VR panel with 2 views, #170); `xr::run(view::Config) -> (Summary, Pacing)` drives `Viewer` (`start_on`, `pace`, `settle`, `done`,
  `warm`): poll, wait, `Viewer::frame`; `xr::stage(camera)` puts the play space on the ground below the camera facing
  its look (until #165); `Pacing` counts frames waited for, unrendered, missed periods (`xr::missed`). Test
  `xr::tests::stereo_layers_differ_by_the_eye_offset` (lean, 256 px, 90 degrees, 64 mm at 1.5 m: 5.56 px measured,
  5.46 expected). Never run against a headset (none here; #174 has the steps).
- Depth submission (#175, ADR 0134): `Xr::depth` (XR_KHR_composition_layer_depth enabled when listed);
  `Session::new(.., near: Option<f32>)` adds a D32 depth swapchain (`DEPTH_FORMAT`, `Frames::depth_images`, 2 layers)
  where offered; `Frames::end` chains an `XrCompositionLayerDepthInfoKHR` per view (min 0, max 1, nearZ +inf, farZ
  near). Render: `Forward::add(.., depth: Option<ImageId>, ..)` draws into it, or with MSAA resolves sample zero into it
  (`Pass::resolve_depth`, `Use::DepthResolve`); `Graph::import_depth`; depth layout is DEPTH_STENCIL_ATTACHMENT_OPTIMAL
  everywhere (OpenXR's); `Context::read_depth`. Client: `Headset::depths`, `draw_views(.., into, depth)`. Tests: render
  `graph.rs` `a_depth_resolve_writes_an_imported_depth_image`; client `xr::tests::the_depth_layers_hold_each_eyes_depth`
  (1x and 4x). The overlay writes no depth. Never seen in a headset (#174).
- Poses (#164, ADR 0124): `civbb_xr::Poses` (`head`, `grips`, `aims` per hand, `None` without valid orientation and
  position; `calibrate` = pressed since the last sync) from `Session::poses(time)`, which syncs the action set made
  and attached in `Session::new` (`input.rs`: grip and aim per hand, calibrate on the left menu button, B on Index;
  `menu` on left A (Index), right menu (simple); shared on Vive (left menu button) and Touch (left Y, ADR 0143, as SteamVR takes Touch's left menu button): a short press is `menu`, a 1 s hold calibrates (`Hold`, `shared` action, ADR 0135); bindings for simple, Touch, Vive, Index) and locates the VIEW space and action spaces in its own stage/local
  space. `xr::frame_loop` sets them after each wait (`Viewer::headset`); `view --xr` adds them as the player's
  source (`Viewer::add_headset`, `Runtime::add_headset`) and refuses `--trackers`.
- The window beside the headset (ADR 0320): `xr/desktop.rs` (`Desktop`, Windows only, on its own thread; closing it asks the session to exit) and
  `civbb_render::Monitor`, which `Headset::present` lets copy the left eye there without ever waiting.
- Recorded sessions (ADR 0319, #174): `view --xr --record <dir>` (`recording.rs`, `Recorder` in `xr::frame_loop`) writes each frame's `Poses` as a line
  of JSON; a scenario's `headset = "<file>"` plays it again frame by frame on its own times (`Replay::frame`, `Stage::wear` and `headset`, ADR 0330; quests are events `quest`, hands have the keys `left`/`right` + `presses`, `takes`, `holds`, `closed`, `pulls`). `--quests <toml>` (`quests.rs`, `Runtime::add_quests`)
  hangs things to do beside the player, `Overlay::quests`; the owner's are in `crates/client/quests/headset.toml`, started by `scratch/174/quests.cmd`.
- Recorded desk sessions (ADR 0322, #390): `view --record <dir>` without `--xr`. `recording/desk.rs` has the format (`Start`, `Recorder`, `Recording`), `view/record.rs`
  what the viewer tells it (from `Viewer::happens` and `frame`), `recording/label.rs` the mark on the screen (F9). A scenario's `desk = "<file>"` plays it
  (`play/desk.rs`): `Stage::lasts` gives each frame its recorded length, `play/clock.rs` turns frames into seconds for log, pictures and `expect`. What the menu or
  the player depends on and the file lacks is refused in `main.rs`: a new option of `view` that changes either belongs into `Start` or into that refusal.
  A window's size goes through `Happened::Resized`, which offscreen renderers follow (`Renderer::resize`).
- Late latching (#167, ADR 0127): `Headset::present` begins, acquires (not when `should_render` is false), then
  locates the eyes, culls, records, releases and ends with the views drawn with; the simulation's head pose only
  poses the avatar, `Camera::stage` places the play space. `Headset<S: Swapchain>` (trait over `Frames`' begin,
  views, acquire, release, end; `targets: Vec<External>` per image). `render_thread::Pace { state, sampled }` rides
  with each XR frame (`sampled` just before `Session::poses`); `Present::latency_ms`, `Drawn::latency_ms`,
  `Summary::latency_ms` = means of sampled-to-`xrEndFrame` and located-to-`xrEndFrame`; `view --xr` prints them.
  Tests: `xr::tests::the_eyes_are_located_again_before_drawing` (fake swapchain, head moved 10 cm between reads:
  8.63 and 8.43 px shift against 8.53 expected, moved poses submitted); ignored
  `xr::tests::late_latching_latency` (release; viewer's two threads, fake runtime paced at 90 Hz, 2016 px eyes,
  MSAA 4, test world, lean copies, head turned to the crowd). Measured 2026-11-28 on the reference PC: 1 copy,
  sampled-to-submit 0.348 ms against located-to-submit 0.209 ms (simulation 0.117 ms); 100 copies (111 draws),
  0.669 against 0.408 ms (simulation 0.239 ms, render thread 0.399 ms). The re-read saves the simulation and the
  hand-over; on a headset also the swapchain wait. Real headset numbers: #174.
- Overlay and UI (#149, ADRs 0116, 0117): `civbb_render::overlay::Overlay` draws a screen-space triangle list after
  the forward pass (`overlay.slang`: 48-byte vertices pulled by address, window pixels, colour times an optional
  bindless texture, straight alpha, no depth; at most 65536 vertices a frame in the client, `MAX_OVERLAY`).
  `Scene::put_flat_texture` adds a mip-less linear RGBA8 slot or replaces one (the caller waits idle first; the
  client does when the glyph atlas's version changes, i.e. when new glyphs appear). `civbb-ui`: `draw::DrawList`
  (rect, sector, disc, line), `text::Text` (cosmic-text 0.19; `Text::new` scans system fonts, 1.56 s in a dev test;
  one 1024² atlas, shelf packing, cleared at `begin` after an overflow, its `version` unique in the process, so another `Text`'s
  atlas is uploaded too; `line` with a caret; `without_fonts` draws no labels), `form` (ADR 0229: `Form::show` lays out and draws a list of
  `Item`s anew each frame and gives what was pressed; `Line`: a text with its caret), `radial`
  (ADR 0117's geometry and controls; `update` pushes `(entry, value)` writes, `draw` the page or puppet). No bundled
  font, no taffy, no SDF yet.
- VR menu (#170, ADR 0130): `Overlay::new(.., views, max)` and `add(.., matrices, vertices)`: one pixels-to-clip
  matrix per view at the head of the overlay buffer (push: matrices and vertices addresses), picked by `SV_ViewID`,
  multiview past one view; `overlay::pixels(w, h)` is the window's. Client `menu::Panel(Pose)` in the play space
  (`facing(head)`: `PANEL_DISTANCE` 0.45 m along the look, upright; `PANEL` 1024 px over `PANEL_WIDTH` 0.5 m;
  `point`, `hit(aim)`, `matrix(stage)`); `menu_system` with `HeadsetPoses` reads `Poses::menu` (open, else back),
  the right aim (else left) as the pointer, that hand's trigger at `CURLED` as press/release, lays out for
  `[PANEL; 2]`; `Overlay::panel` rides into the snapshot; `gpu::draw_views` draws the list on the panel in every eye
  (stage from the snapshot's camera), in window pixels only with one view and no panel. Snapshots circulate boxed
  through the render thread (`Message::Frame(Box<Snapshot>, ..)`, clippy's large enum variant). Test
  `tests/menu.rs` `in_vr_the_menu_opens_on_a_panel_and_a_ray_flips_a_toggle`; render `tests/overlay.rs`
  `each_view_draws_with_its_own_matrix`. Never seen in a headset (#174).
- VR pointer (#196, ADR 0145): `overlay::Vertex::depth` (shader pad word) moves a vertex along its matrix's third
  column; the panel's matrix holds the normal in metres per pixel there. Client `menu::Ray { from, to, eye, hit }` in
  panel pixels and depth (`Panel::local`, `Panel::ray(aim, head)`, `RAY_LENGTH` 1 m on a miss), set on
  `Overlay::ray` by `menu_system` from the pointing hand's aim while the panel is open; `gpu::overlay` appends
  `Ray::draw` (strip facing the eye, 2.5 mm, fading on a miss; dot 5 mm with a rim on a hit) after the list. Tests:
  `tests/menu.rs` VR test (ray ends, vertices), render `depth_moves_vertices_along_the_third_column`. Not yet seen in
  a headset (#196 needs-user).
- Comfort (#171, ADR 0131): `overlay::Vertex::space` picks a matrix set (`SPACES` = 2, `views` matrices each; push
  carries the view count); set 0 window pixels or the VR panel (zero matrices in a headset without a panel), set 1
  `overlay::lens(View::tangents)`, the plane one unit in front of each eye. Client `comfort.rs`: `Comfort`
  (`vignette` strength, eased `amount`), `comfort_system` after the player and stage systems (motion of
  `Camera::stage` in VR, of the player's origin on the desktop; jumps over 2 m or 15° count as none), `vignette()`
  ring of 48 segments drawn first by `gpu::overlay`. `view --vignette` (default 1 with `--xr`, else 0), `--seated`,
  `--one-handed left|right`; locomotion page entries `first + 2..=4` (`menu::LOCOMOTION`). Seen in a desktop capture
  (`view --avatar lean --world --vignette 1`, W held: edges darken); not in a headset (#174).
- View effects (#300, ADR 0253): `civbb_render::Look` (hue, grey, wobble, waves, phase, blur, blocks, edges; sizes in
  tangents) and `LookPass`, which shows the scene's image in the target through it, under the UI. Client: resource
  `effects::Effects`, `Snapshot::look`; `Gpu` holds the image only while a look is on. Items set it
  (ADR 0255, `toys/effects.rs` `effects_system`: what the own player holds or wears after having held it, summed, capped, eased
  at cap per 1.5 s, times `Toys::effect_strength` kept in `Settings::effects`; `Toys::stop_effects` on O, the right stick's click
  and the menu's "Effects" page). An item's image (ADR 0257, `toys/image.rs`, `Overlay::image`, drawn first in the overlay): one
  at a time; a turning or zooming one is sampled from a mip of at most 64 texels (`overlay::Vertex::level`), else held still.
  Cost and the caps in a headset not measured.
- Mirror (#206, ADR 0174): `civbb_render::Surface::reflect(views)` gives a `Reflection` (views from behind with the mirror as
  near plane, crop matrices for culling, area for the scissor), or `None` when unseen; `Mirror` holds the image at the
  target's size (`SCALE` 1.0, ADR 0325) and the surface's pipeline; `Forward::add(.., mirror)` draws a "mirror" pass, then the surface first in the forward
  pass. `Use::Sampled`, `Pass::sampled`. Client: resource `mirror::Mirror { surface, on, faced }`, `Snapshot::mirror`,
  `IslandSnapshot::seen` (`Directly` and `InMirror` for a hidden head, the second under the key's complement); `Gpu` makes the
  image for the target's size and retires it when off. `world::MIRROR`; M or the Locomotion page; `view --world --mirror
  on|off|near`. No LOD bias (#63), one mirror, none in mirrors; marks above talkers don't show in it. Cost with
  36 avatars at 4128x2208: 0.7 to 1.3 ms of GPU, 0.1 ms of CPU (ADR 0325; single runs jump by 2 ms); 328 MB of images at 4x MSAA.
  Never seen in a headset.
- Scenarios (#381, ADR 0312, `civbb_client::play`): `scenario` reads the TOML and checks all that needs no file, `log` writes
  the JSON lines (a value when it is beyond its tolerance, events always), `watch` fills the log from a `Runtime` after each
  frame (`island/seen.rs` gives the eyes and animator), `query` answers about a log.
  `expect` (ADR 0316) is judged after the run on log and pictures (`expect`, `measure`): a `key` or `event` of a `who`,
  `picture`/`pictures`, or a `diff` (the changed share of the picture, or of the parts `who`, `mesh`, `material` name; `least`, `most`; read in `expect/read.rs`); `from`/`to`/`at` take seconds or the name a `{ mark = "x" }` step gave; `known = <issue>`
  has to fail. A new event's name goes into `log::EVENTS`.
  `civbb-client play <scenario.toml> [--out <dir>] [--show]` plays one (`run`; `steps` sets each frame's input, `pictures`
  saves `<frame>-<name>.png` and, from every one of the scenario's `cameras` (ADR 0317: still, third person, or
  following a part of an avatar), `<frame>-<name>-<camera>.png`). The steps `menu` (1 to 8 names: Tab, cursor and left button,
  page by page, never a parameter; a button is held 0.5 s; after a button or toggle the menu is closed again, a page or dial stays
  open), `dial` (0 to 0.99 of the open dial, then closed) and `resize` work as the window does (`play/menu.rs`); `player`'s
  `vignette` is in the log. `diffs` compare two moments (a time, or a `picture`
  step's name) in the own view or one camera's (`diff`): a line of `diffs.jsonl` with the share and box of the changed pixels
  and, for every island's mesh and material either picture shows, its pixels and changed ones; the heat image is
  `<second frame>-diff-<name>.png`.
  `sheets` (`films`, at most 20 films in all) are contact sheets `sheet-<name>.png`, from `from` to `to` (else the run's end) one
  picture every `every` seconds, its time above it, at most 100 pictures and 1600 x 900 (`sheet`). `curves` are `<name>.csv`: for
  each frame the pixels that show `who` (`avatar n` or `world`, which a flat ground isn't; its `mesh`, `material`), their mean
  colour and brightness (`curve`); the names are checked in frame 0. `videos` (at most 4) are `<name>.mp4`: every frame goes
  to `ffmpeg` as it is made (`video`; 0.3 GB of it at 2560 x 1440, the client 20 MB more); without it, or when it fails, a
  message and no video, same log and exit code; a change of the picture's size ends it. Each film has one `film`
  event when it has ended, with its `file` if that was written, else `unwritten`; a run fails at once where a film's file is
  still there after clearing (the user's); nothing measured on a picture is in the log. The run folder is `target/play/<name>`; `play query <run folder> [filters]` asks its log.
  Scenarios are in `crates/client/scenarios/` (`eyes`, `crouch`, `mirror`, `fade` with the generated `fades`, `lean` whose toggles cross-fade for 1 s; `first_person`; `orbit` watches #372 as `known`), all played by `cargo xtask play [name]`. Their generated
  avatars have the built-in animations (they crouch and lie down to the eye), but not in a `desk` replay. A run ends when the steps are done and every time in `pictures` has
  its picture; those are called `<frame>-at.png`. `--show` plays in a window at normal speed: the same log without pictures;
  closing the window fails the run with "closed". Of the folder, `diffs.jsonl`, the log and the files an earlier run's own log names
  (`picture`, `film`) are deleted first; every other file is the user's: one under a picture's or film's name fails the run, and
  a refused film deletes nothing. Without `--out` the scenario's own names that no log knows go first (`run::sweep`).
  Exit 0, 1 failed, 2 not readable, 3 a `corpus/local/` or `out/` file is missing. A failed expectation plays the run again
  (`judge`), pictures around the times into `around/`. A scenario gets into the gate by a test of its own in
  `tests/scenarios.rs` or `tests/scenario_steps.rs` (generated avatars, at most 10 s).

## Runtime (`core`, `anim`, `dynamics`, `client`)

- Animated materials (ADRs 0025, 0099): `civbb_anim::material` reads and writes a `MaterialField` as stored;
  `Target::Material(mesh, field, component, srgb)` per renderer, `srgb` slots decoded with `to_linear` when applied. `Model::animated_materials`
  and `Island::materials` give each island its own records for animated renderers; the viewer rewrites changed
  records through `Forward::add`'s upload pass. As recorded (ADR 0067): defaults from the renderer's material 0 (0
  when it lacks the field), components no curve animates are 0 (baked by the importer, ADR 0099), animated colours
  converted from gamma even when `[HDR]`; the default of a bound `[HDR]` emission is its saved value
  converted too, baked by the importer into that renderer's material (ADR 0173, `bound_hdr` in
  `unity_clip/hdr.rs`).
- `civbb-core`: shared math, `jobs` (ADR 0105, #140: an own fork-join `Pool`; `broadcast(job)` wakes every pool
  thread with one `notify_all`, runs the job on the caller too and waits only for threads that took it in time; pool
  threads spin 200 µs for the next job before sleeping; `islands(pool, ..)` broadcasts one closure that takes islands
  from a shared iterator; `pool(n, on_spawn)` has n - 1 threads; `default_workers()` cores minus 2; no bevy_tasks or
  rayon in core), per-system `Counters` (a resource; avatar systems, contacts and, in the runtime, extract per island),
  `profile` (#136: `zone(name)` guards, `start()` in the client's `main`, `frame_mark()` after each `Runtime::step`;
  Tracy only with the off-by-default `profile` feature, `cargo build -p civbb-client --release --features profile`;
  zones per `Counters::time` system, per island job (`island`), the `avatars` system, the render thread's `render`,
  the renderer's `wait` and `present`, and each render graph pass by name; the gate never builds the feature),
  `schedule::frame()` (ADR 0103: the `Frame` schedule, `Step` sets in design doc §5's order, chained; `Dt`).
  `civbb-client`: `Model`/`Island` (a component; animator, constraints, IK, dynamics, world poses),
  `frame::step` (plain: islands then the contact pass feeding next frame's parameters, ADR 0020; parity and the
  collapse tests use it) and `frame::Runtime` (bevy_ecs world, one entity per island, the island and
  contact systems in `Avatars`/`CrossAvatar`, `Permits` and `Workers` resources; the bench and viewer use it, #131).
  After the contacts, `reaching.rs` hands each island's hands (else a capsule per humanoid palm) to the chains of others
  that let others' hands, one frame late, if `permits` lets the sender; bounded in size and to the 40 nearest (ADR 0256); an author's global colliders (`shared`) go the same way (ADR 0264).
  Packages (#134, ADR 0104): `package::Package` (validated `Document`, `Arc<Model>`, decoded textures kept in RAM for a package
  that comes back,
  process-unique `id`) behind `Handle = Arc<Package>`; `package::spawn(load)` runs a load on bevy's `IoTaskPool`
  (cores / 4 threads, not pinned), `package::read` verifies and decodes a file
  against a public key file (hex, one key per line; `civbb keygen` and `build` write `<key>.pub`; a signing key is refused). `Runtime::spawn_package(&handle, id,
  local, origin)` adds `Spawned(seq)` + `Shows(handle)` + the island; `Runtime::despawn(e)`. Despawn reorders the
  ECS table: extract sorts by `Spawned`; the contact pass needs no order (receiver value = max over senders).
  `frame::workers()` is the shared pool (pool threads kept to the fastest core class, `affinity::keep_to_performance_cores`);
  `Runtime::with_workers` and `frame::step_on` take another. The executor is single-threaded (one system per set so
  far); bevy's `ComputeTaskPool` is a global `OnceLock` and unused. bevy_ecs has
  default features off: the derive macros need it as a direct dependency of each crate that derives.
  `civbb-client bench [--package <pkg> --key <key>.pub]` prints JSON (#23, #57).
- Desktop player (#141, #142; ADRs 0106, 0107): `player.rs`, `Runtime::add_player` (`Input`, `Player`, `Camera`
  resources; a system in `PosesIn` moves the player's island through the `WorldMesh` resource, the viewer's first
  copy). WASD, Shift runs (walk 2, run 4, strafe 2 m/s), Space jumps (3 m/s, gravity 9.81), mouse look, V
  cycles orbit/first/third person (own head hidden in first person; in orbit the left button turns, the right one moves the view up and down: `Orbit::drag`), C/Z toggle crouch/prone (`Upright` 0.55/0.25,
  half/quarter speed), Shift+F1..F8 gestures; on a seat and in a floor pose the mouse turns the view apart from the body
  (`Player::aside`, ADR 0333, `player/look.rs`: 90 degrees to each side, all the way round in third person, none in VR; the
  head follows by `ik::Targets::aside`; getting up takes the view's yaw, `face_view`, under a still eye; where one looks is `Player::heading`). The eye rests where the posture has the head: `Model::leans` (`island/postures.rs`, the
  animator run once, still; done by `load_avatar`, for a scenario's generated avatars by `run::generated`, and for an avatar chosen on the start screen by `package::measure` once it is worn; frames only ask `leans_known`), `Player::lean` glides
  there in 0.2 s and keeps off floor and walls, 0 standing and in VR; camera and aim start at it (`Player::eye`, `aims_from`).
  AFK while unfocused; it sets the island's platform values each frame
  (`Island::set_platform`). Gamepads (#148, ADR 0115): `gamepad.rs`, `Pad` (all pads merged; `button`, `axis`,
  `reset`, `apply` adds the sticks to the keys' `Input` each frame), `Turning::Smooth(rad/s)`/`Snap(rad)`; the
  viewer polls gilrs in `Viewer::frame`, `view --turn smooth|snap`; `tell` prints each pad's name, ids and mapping, and buttons without a name (#195). Start opens the expression menu (#149).
- Expression menu (#149, ADR 0117): `menu.rs`, `Runtime::add_menu` (`ExpressionMenu` and `Overlay` resources;
  `menu_system` in `PosesIn` before the player's): reads the player island's package menu, applies `Tab`/Start
  toggles and the viewer's `Pointer` (position, press, release, back; presses cleared after each frame), writes
  through `Island::set_param` (coerced to the type the entry holds; `Island::params` reads), draws into `Overlay` (atlas
  `Arc` and the island key for icons), which `extract_system` copies into `Snapshot::overlay`. The viewer starts
  `ExpressionMenu::load_fonts` (a thread) at start; opening frees the cursor, closing recaptures outside orbit view.
  The arrow keys move it left, middle, right (`ExpressionMenu::shift`, `Ring::beside`), in orbit view.
  Sticks (#158): `ExpressionMenu::stick`
  (x right, y up) replaces the mouse position by `Ring::stick` (full deflection at the outer radius, under 0.3 the
  centre disc, puppets read the deflection); the viewer sets it from the pad's right stick from its first move until
  the mouse moves; while the menu is open `Pad::menu_button` maps South to press/release and East to back, other
  pad buttons do nothing and `Pad::apply(.., look: false)` keeps the right stick from turning. VR placement: #170.
  Locomotion page (#160, ADR 0121): `with_locomotion` appends a "Locomotion" submenu to a copy of the root (rebuilt per
  package id, `civbb/pose` presence and `WorldRules::flight`): Stand/Sit/Lie down on synthetic entry n (the island's
  parameter count), Fly on n + 1; the menu reads `fill`'s buffer (island params then those two from `Player`) and
  routes writes at or past n to `Player::floor_pose`/`flying`.
- Kept settings (#306, ADR 0230): `settings.rs`, resource `Kept` (`Kept::open(folder)`, `Runtime::add_kept`, `view::Config::kept`; `None` in
  tests, `measure` and `view --frames` without `--data`). `give_system` (`PosesIn`, before the menu's) gives kept values to whatever appeared
  (`Hearing`, `Voice`, `Devices`, `Vr`, `Toys`, the avatar worn); `notice_system` (`Extract`) compares with the last frame and keeps what changed, so
  flags and defaults never get into the file. A new setting: a field in `Settings`, one in `Seen`, lines in `give` (or `Flags::over` where
  `view::Config` has it) and `notice`, bounds in `checked`. `settings/avatars.rs`: saved parameters by content id, for a rebuilt avatar by name; the body
  trackers' calibration (ADR 0235) by content id only, neither given nor kept with `Scripted` trackers, and given only if `Trackers`
  is there before the avatar is.
  `settings/items.rs` (ADR 0235): how worn items sit, by content id and part.
  `settings/file.rs`: the thread that merges changes into the file under a lock, atomically; keys it doesn't know stay. `data::folder()` is
  the client's folder. Headset menu: Locomotion, Sticks (snap turning, steer by hand). On the
  desktop snap turning is on Locomotion itself (`Player::turning`, kept apart from the headset's). Last on that page, "Reset
  avatar" > "Yes, reset" puts every `external` parameter but triggers back to its default and forgets the chosen eye height
  (ADR 0315). The writer takes a null for "no change", so the file then holds `eye_height: 0`, which reads as none. Tests: `tests/settings.rs`, `tests/alloc.rs`.
- Lip sync (ADR 0172): `civbb_anim::mouth` fades the face's viseme shapes, at rest until `Island::speak`, so parity is
  unchanged; it stays out while the animator has the `Mouth` part or the avatar's mouth is tracked. Menu page "Voice":
  `menu/voice.rs`, entries after the locomotion page's; only there when the `Hearing` resource is.
- Scaling and stations (#147, #156, ADRs 0114, 0271): `Player::eye_height` (`None` = the avatar's viewpoint height; chosen within
  0.2 to 5 m, `=`/`-` multiply by 1.1) gives `Player::scale` = eye over own, written to `Island::origin.scale`
  (viewpoint, cameras, bones, IK goals in avatar space follow); speeds and `Body::scale` (capsule, step) scale by
  it, the jump speed by its square root; platform velocities are in avatar metres. `ScaleFactor`(`Inverse`),
  `EyeHeight`, `EyeHeightPercent`, `InStation`, `Seated` set each frame. A world's eye heights
  (`WorldRules::eye_heights`) hold the scale, also unchosen; `eye_height` keeps the choice. `station.rs`: `Station`
  component (seat = point on the surface, yaw, exit, `seated`), `Station::all` from the world's document, `nearest`;
  seated, the origin is `Station::origin` each frame: hips (`anim::defaults::sitting`) `PAD` above the seat. A seat
  with a remote island `in_station` within 0.3 m on the ground is taken; E (`Input::interact`) sits within 1.5 m
  (grows with the scale, never less), jump or E leaves to the exit; seated the body neither moves nor turns, the view
  alone turns and pitches (below). Seats go with what scripts move (ADR 0307): a world's stations have `Nodes`; `follow_system`
  (`CommandApply`, with scripts) puts seat and exit where the nodes are drawn and takes the sitter, camera and play
  space along (turn about +Y only); a seat switched off, or in the own hand, is not sat in and lets its sitter go at the exit.
  `clash_system`: of two who sit down in one seat within 2 s the higher player number gets up. Test world bench
  (`civbb_corpus::world::{SEAT, EXIT}`, 0.45 m, behind the player) is in that world's document. Not built: others
  shown on a moving seat (they trail it), scripts and stations, station animations. Floor poses (ADR 0119): `Player::floor_pose`
  (`FloorPose` Sitting/Lying), X or D-pad down cycles it (`Input::pose`), only when the island's document has
  `defaults::POSE`; posed the body neither walks, turns nor jumps, moving or jumping ends it; the player system
  writes `FloorPose::value` into that entry. Flight (ADR 0119): `Player::flying`, F or D-pad up toggles it
  (`Input::fly`) only while `WorldRules::flight` (resource, off by default; `WorldRules::of` takes it from the
  world's document, ADR 0270; off inside a hub's instance; the server check #159); `Body::fly` slides along the view direction without gravity,
  never grounded. Radial menu page for both: ADR 0121 (see the expression menu).
- Character controller (#144, ADR 0110; Jolt deferred to Phase 2 world content): `controller.rs`, `WorldMesh`
  (world triangles; those standing still are in a tree of boxes (`controller/index.rs`, ADR 0335) that rays and walking ask,
  with the loop's answers: 68 rays 0.15 ms and a step under 0.15 ms at 250,000, about 1 s more start at 4,000,000;
  meshes that move are still a loop (#408); `plane()` is `add_player`'s default, `from_document` takes rigid meshes, `add` more;
  `controller/moving.rs`, ADR 0285: meshes a script moves or hides collide where drawn, nobody is carried sideways)
  and `Body::step` (vertical capsule r 0.25, `Body::height` by `Posture::height` 1.6/1.0/0.5 (ADR 0118: getting up
  only where `WorldMesh::fits`); overlap resolution in substeps of r/2; walkable ≤ 45° pushes
  straight up; an edge or corner contact below the feet's sphere and within the 0.3 m step of the frame's starting
  feet height is a step edge, lifted onto; taller risers up to 0.3 m by up-across-down; snap down a step when walking
  off, else fall; `Grounded` = walkable within 1 cm). Test world `civbb_corpus::world()` (CC0 rigid meshes, world
  role, flight allowed): `civbb-client view --world` spawns it at the origin as an island; the player
  starts at the origin facing +Z towards it, so the orbit camera (at +Z) has it behind.
- Built-in locomotion (#143, #151, #152; ADRs 0108, 0109): `civbb_anim::defaults::apply(&mut Document)` merges generated
  muscle-space clips into a humanoid with muscle frames: fills empty `proxy_*` clips by name (`defaults::proxy`;
  emotes, ADR 0250: `defaults/emotes.rs`, key poses per `Emote`, `Emote::hand` the fingers' shape where it matters: disapproving
  raises the right index finger, clapping flattens both hands, and `Poser::meet` solves on the avatar how far they close until their skin
  (without thumbs) touches, ADR 0334; `P::lift` = height off the floor, `BodyRig::held` keeps
  seated ones' hips on the chair, standing one-shots are over by 0.72 to 0.8 of the clip; `pass_through`, ADR 0318: a state on a
  filled standing or sitting clip that it leaves by an exit time up to 1 without conditions gets a still one of 0.1 s) and adds `civbb/locomotion` (Base: standing/crouching/prone 2D freeform trees on
  `VelocityX`/`VelocityZ`, falling on `Grounded`, postures at `Upright` 0.7/0.4; state 4 `Still` plays `civbb/idle` from below 0.2
  to above 0.4 `VelocityMagnitude` (a headset's head is never still, ADR 0334). The idle (also `proxy_stand_still`) is 8 s, two breaths to one sway with mean zero, hips held; in a blend
  tree, whose clips share their cycle, 4 s with one breath; its first frame is standing still), `civbb/hand_left`/`_right`
  (Gesture: any-state per gesture value, fist blended by its weight, masked per hand) and `civbb/action` (AFK,
  sitting, floor sitting and lying on `civbb/pose` 1/2, an owner-synced int 0..=2 (ADR 0119); raises the Action
  group; floor poses and the seat hand over directly) to empty groups, plus the platform entries they read. An avatar
  with an Action layer of its own gets `civbb/sitting` (group `Sitting` above Base and Additive, weight up while `Seated`;
  no floor poses, ADR 0329). `defaults::Poser`
  grounds each key (`defaults/ground.rs`, ADR 0329): the lowest human bone without shoulders, arms, hands and fingers
  (crawl and emotes: without fingers) at the rest pose's lowest of those; floor sitting and lying put the lowest skin
  (strongest joint a human bone outside the arms) at y 0, dying and getting up the lower of both. Muscle signs on our rig: front-back
  of spine, chest, neck, head and arms positive backwards, nods positive up, upper leg in-out positive out, upper
  leg front-back 0.6 standing (more negative is forward), stretch 1 straight, finger stretch +1 open. Only the
  viewer's package load applies it (`main.rs`); parity, `measure` and bench show packages as built. All 13 corpus
  exports validate merged; KohzieBoi, Megumi, Ostgaroa and Taro run on the generated layers.
- Full-body IK, 3-point (#145, ADR 0111): `civbb_anim::ik::Solver` (per `Model`, `None` unless hips, spine, head,
  arms and legs are mapped) runs in `Island::step` between constraints and dynamics on `Island::targets`
  (`ik::Targets`: head and hand `Goal`s in avatar space, `look` = view pitch; the default changes nothing, so parity
  is untouched). Head goal: hips follow its height, the spine bends towards it, hips take the rest, legs
  keep their animated feet. Limbs: two-bone, unreachable stretches straight. Knees bend towards the animated middle
  joint, else a rest pole (forward). An elbow without a tracker (ADR 0323) bends towards a pole (down, out, back) plus
  where the goal hand's rest skeleton has the forearm, each without its part along the shoulder-hand line. Pose sources `Animation` (tracking control) skip a part.
  The desktop player sets `look` (chest 0.2, neck 0.3, head the rest). 6- and 10-point (#146, ADR 0112): `hips`,
  `chest`, `feet` goals and `elbows`/`knees` hint points; the spine is FABRIK (up to 40 passes, fixed arrays; CCD
  stalled with pinned hips); 3.5 to 4.4 µs per solve for 3, 6 and 10 points (lean, release). Trackers (#146, ADR
  0113): `civbb_anim::tracking` (`Role`, `Devices` = an optional pose per role in tracking space, `rest(avatar)`,
  `Calibration { offsets }`, ADR 0144: `new(avatar)` = fixed head and hand offsets, the head on a headset at the
  viewpoint (forward too) looking `AHEAD`, `astray(avatar, head, ratio)` = how far the head's bone is over ground from
  its rest place, each hand on its wrist in OpenXR hand joint axes (`hand_axes` from the
  rest skeleton: middle finger, index/little across, else along the arm and palms down); `wear(avatar, devices,
  ratio)` = the rest-pose calibration of body tracker roles only; `targets(&devices, ratio)` allocates nothing;
  `wearing(bones, ratio)` the inverse, for scripts and tests). Client `tracking.rs`: the `Trackers` resource
  (devices, `calibrate` request, offsets by package id made on first sight, in memory only, #155, `height` = the
  user's standing eye height in tracking metres, `ratio(avatar)` = its eye height over that, 1 until known) and
  `trackers_system` after the player's in `PosesIn` (overwrites the player island's targets every frame, `look`
  included); `Runtime::add_trackers(Option<Scripted>)`; `view --trackers 3|6|10` plays scripted paths on a user
  1.1x the avatar, its body trackers calibrated on the first frame. Headset source (#164, ADR 0124; moved into
  `vr.rs` by #165): head and wrists as `Head`/`LeftHand`/`RightHand` through `vr::from_play_space(&Vr::play, ..)`
  (wrist = the tracked wrist joint, else `hands::wrist(grip)`: grip axes turned back, 6 cm to the arm, 2 cm to the
  back, a guess for #174), calibrate button ORed into `Trackers::calibrate` only while a body tracker is tracked. Body trackers (#168, ADR 0128): XR_HTCX_vive_tracker_interaction enabled when offered
  (`Xr::trackers`), one `tracker` pose action with a subaction path per role (`civbb_xr::TRACKERS`: waist, chest,
  feet, elbows, knees), located into `Poses::trackers` and mapped by `vr_system` to `Hips`..`RightKnee`;
  `Player::vr` follows the calibration from the frame after it. Bones are placed by walking parents up to an anchor (no pose cache).
- On a seat (ADR 0330): `Vr::sit`, from `stage_system`, puts `Vr::play` where the headset has the head's bone as `Sitting::head` says, and keeps what it added in `Vr::seat` to give back.
- VR player (#165, ADR 0125): `vr.rs`, `Runtime::add_headset(Vr)` (`HeadsetPoses`, `Trackers`, `Vr` resources;
  `vr_system` before the player's, then `trackers_system` and `stage_system` after it). `Vr::play` = tracking space
  from the play space (starts as the half turn about +Y; user metres); `vr::stage(player, play, ratio)` = the
  avatar origin carrying it at `Trackers::ratio` times the player's scale, written to `Camera::stage`
  (the render thread's `Headset::present` uses it, else `xr::stage(camera)`). Each free frame (not seated, posed,
  interacting or posing): the body turns after the head past `FOLLOW` 45° at once, and after what stays past
  `SETTLED` 15° with a time constant of `SETTLE` 2 s (`play` turned back); then `astray` of the head's bone
  (`vr_system` makes the calibration) becomes `Input::step` (world metres, moved through `WorldMesh` like walking)
  and is taken off `play`, so turning about the neck moves no body, the eyes are the viewpoint ahead of the capsule's
  axis, and walls push the view back. Stick turns are about that axis. Sticks feed `Vr::pad` (a `Pad`: dead
  zones, `Turning`, click to run); the left stick turned from the steering yaw (`Steer::Head` or `Hand` = left aim,
  `view --xr --steer hand`) into body forward and right. While flying the
  view pitch is the steering pose's (#199). User height (ADR 0144): `Vr::height` (menu: My height) else an
  estimate (first head y, rising with `RISE` 2 s, never falling) into `Trackers::height`; the VR locomotion page
  has Bigger/Smaller (`player::RESIZE`). `Input::height` (head y × ratio / eye height, from the first frame)
  sets `Upright` and `Posture::at` (bands 0.7/0.4 = `defaults::CROUCH_BELOW`/`PRONE_BELOW`). `Player::vr` =
  TrackingType (`tracking_type`: 6/4/3), `VRMode` 1, view always first person. XR actions (`crates/xr/src/input.rs`):
  grip, aim, `stick` per hand, `run` (left stick click), `jump` (right A; Vive right menu), calibrate, and (#166,
  #176, ADR 0126) per hand `trigger`, `trigger_touch`, `squeeze`, `thumb` (any thumb surface, ORed) into
  `Poses::fingers` (`None` without trigger and grip), `interact` (right B; Vive right trackpad click; simple select)
  ORed into `Input::interact`. `vr::curled` (thumb touch, index touch or pull ≥ 0.5, grip ≥ 0.5 for the other three)
  and `vr::gesture` (curled fingers to legacy 0..7) set `Input::gestures`; `Input::weights` = the trigger pulls in VR
  (`None` on the desktop: 1 for a fist key). Hand tracking (#169, ADR 0129): XR_EXT_hand_tracking when offered
  (`Xr::hands`), `Poses::hands` (26 joints); `hands::muscles` to Unity's 20 finger muscles per hand (default ranges;
  thumb base zeros are guesses), `hands::curled`/`pull` make the gesture and weight when joints exist (the trigger
  still the weight when a controller reports one), the wrist joint places a hand (ADR 0144).
  Bare hands (ADR 0323): `hands::hands_system` says once a frame what each hand does (`hands::Felt`): a controller that
  tells nothing beside joints seen open is none, until it tells something (an open hand that loses tracking has to be seen open again); a bare hand closes by its three holding
  fingers, its pinch is the trigger (2 cm, let go at 3.5 cm, never while closed) for all that reads one through
  `hands::Headset` (press, pickups, menu, start screen, scripts), its index bend the weight; `HeadsetPoses` stays as
  told. Opening the menu with bare hands is not built (#392).
  `Trackers::fingers` -> `ik::Targets::fingers` (every frame, no calibration) -> `Island::step` writes them over the
  animated fingers with `Rig::write_fingers` where `LeftFingers`/`RightFingers` are tracked. A tracked thumb's base (its first
  two muscles) follows the joints at 400 degrees/s at most (`hands::steady`, ADR 0332); gestures, fist and pinch read them as told. The viewer rewrites `Input::forward/right` each frame and `vr_system` adds onto
  them: runtime tests reset them per frame. Seated and one-handed modes (#171, ADR 0131): `Vr::seated` lifts
  `play` once by calibrated standing eye height minus the head's (`lift`), `Vr::one_handed` maps one stick to
  forward/back and turn, a push of `RUN_AT` 0.9 runs, its click (`Poses::clicks`, per hand; replaced `run`) opens
  the menu. Tests in `tests/vr.rs` and `tests/menu.rs`. Bench (`reach` in `bench.rs` sets all three goals and the pitch on every island):
  IK 4.5 µs per avatar on 1 worker (lean and bloated alike), bloated 100 avatars 6.96 to 7.74 ms/frame on 1 worker,
  unchanged at 13 workers (0.81 ms).
- Face and eye tracking (#172, ADR 0132): xr enables XR_EXT_eye_gaze_interaction (a `gaze` pose action,
  `Poses::gaze`), XR_FB_face_tracking2 and XR_HTC_facial_tracking when offered (`crates/xr/src/face.rs`: raw function
  tables, tracker absent when creation fails; `Poses::face` = `Face::Fb { weights[70], eyes }` or `Face::Htc { eyes,
  lips }`). Client `face.rs`: `Shape`/`SHAPES` (77 Unified Expressions shapes as `v2/<Shape>`), `Expressions::new`
  by VRCFT's Meta and SRanipal tables, `simplified()` (49 VRCFT simplified parameters, formulas ours), `gaze(head,
  gaze)` -> `v2/EyeX/Y` and per eye; `face_system` (chained after `vr_system` in `add_headset`, `FaceTracking`
  resource) writes them into the player's external entries named so or `<prefix>/` so, and into binary bools
  `name1/2/4..` + `nameNegative`; `EyeTrackingActive`, `LipTrackingActive`, `ExpressionTrackingActive`; values hold
  while tracking is lost. Tracked eyes go to `Island::track_eyes` and, as
  `FaceTracking::eyes`, into the pose. Tests in `tests/face.rs`.
- Automatic eyes (#178, ADR 0168): `civbb_anim::eyes`: `Eyes` (compiled `Face::blink` and `Face::eyes`), `Head`
  (viewpoint and axes on the head bone), `State` (seeded blink clock, target choice, look angles). Client `look.rs`:
  `look_system` in `Avatars` before `islands_system`, added by `Runtime::add_eyes` (the viewer only; parity, bench and
  tests without it are unchanged), calls `Island::advance_eyes` with every `Island::eye_point` of the last frame.
  `Island::step` turns the eye bones after the animator, before constraints; `Island::shape_weights` adds the blink and
  look shapes last. While the headset tracks the eyes (and `HOLD` 1 s after) they follow `eyes::Gaze` (degrees left and
  up, lids) given to `Island::track_eyes`, by `face_system` for the player and `remote::drive` for others (ADR 0177). Off while
  the avatar's `EyeTrackingActive`
  entry is on, or while the `Eyes` pose part is on Animation; an animation away from rest keeps its shape or bone.
  A user's tracked mouth is not sent (#242). `civbb_corpus::eyes::add` gives a
  generated avatar eyes that can be seen (whites on the head, pupils on the eye bones; a blink flattens both). 0.8 us per frame for 40 avatars. Tests: `anim/tests/eyes.rs`, `client/tests/look.rs`.
- Haptics (#173, ADR 0133): xr `haptic` output action per hand on `<hand>/output/haptic` (all four profiles),
  `civbb_xr::Pulse { seconds, frequency, amplitude }` (0 s = runtime's shortest, 0 Hz = runtime's choice),
  `Session::pulse(hand, pulse)`. Client `vr::Haptics([Option<Pulse>; 2])` (added by `add_headset`; `pulse` keeps the
  strongest per hand per frame); `xr::frame_loop` takes it after `Viewer::frame` (`Viewer::pulses`) and sends it.
  `menu_system` ticks the pointing hand (`HOVER_PULSE` 10 ms, 0.25) when the hover changes to another sector or the
  centre and pulses (`PRESS_PULSE` 20 ms, 0.6) on a trigger press while open. Test in
  `tests/menu.rs` (VR case). Never felt on a headset (#174).
- Touch on the hands (#179, ADR 0136): `touch.rs`: `Model` compiles `touch::receivers` (a palm sphere per humanoid
  hand, others only, tags `TAGS`, constant, no parameter); `Island::feel_hands` appends them to a copy of the rig
  (`felt`, used by `participant`; the contact state restarts), `Island::hands_touched`; `touch_system` (added by
  `add_headset`, after `contacts_system` in `CrossAvatar`) gives the player's island the receivers and pulses
  `TOUCH_PULSE` (15 ms, 0.4) on a hand whose touch starts. Test `tests/touch.rs`. Never felt on a headset (#174).
- Benchmark on the reference PC (release, bloated, #132): 100 avatars 7.03 ms/frame on 1 worker, 0.756 ms on 16
  (9.3x); 1000 avatars 71.6 ms to 7.06 ms (10.1x). 2026-12-25: 7.63 and 0.76 ms, animator 5.8 µs per avatar (5.1 before #278). The bench makes one pool per worker count and drives frames from
  a fresh thread (`measure` pins it, 1 worker, ADR 0080). Corpus constraints (#57): lean
  2 twist helpers, bloated 67 (twists and tail bones). The constraint pass places only the nodes constraints read
  and keeps its scratch per island (#66): lean 0.97 to 0.49 µs, bloated 12.7 to 9.45 µs per avatar on one worker.
  `Island::step` allocates nothing after warm-up (#135, `tests/alloc.rs`, a counting global allocator): the
  dynamics solver keeps its world poses, collider placements and grab path in `State`'s scratch. Bloated 100
  avatars, 1 worker: 7.21 to 6.96 ms/frame. Whole frames too since #139 (`frame::step_on` and `Runtime::step`,
  since #310 with extract, one worker): `contact::step_with` keeps its buffers in a `contact::Scratch` (broadphase grid a
  sorted (cell, sender) list instead of a `HashMap`; receivers placed in the second loop; `touching` lists reused),
  frame.rs keeps the participant and `&mut Island` buffers (`frame::recycle`, the standard in-place collect
  reusing a `Vec`'s allocation for borrows; a thread-local scratch for plain `step`, `Local`s in the systems), and
  `jobs::islands` allocates nothing with threads either (#140; `tests/alloc.rs` counts only the calling thread).
  Contact pass 100 bloated: 0.042 to 0.024 ms/frame. Viewer (vsync, 100 bloated, 13 workers, #140): simulation
  1.52 to 1.00 ms/frame, island step wall 1.35 to ~0.85 ms, extract 0.126 to ~0.087 ms; render thread 0.69 to
  0.74-0.84 ms (the spin competes). Without the spin only ~5 of 13 threads start a step promptly: Windows wakes
  threads on idle cores late (the owner's plan parks cores down to 4 %, `powercfg /qh scheme_current sub_processor
  CPMINCORES`).
- Audio events (ADR 0162): `Instance::audio: Vec<AudioEvent>` holds the last update's events (stop, settings, play in so
  many seconds), cleared each update, capacity fixed at creation, for every viewer's instance; consumed by
  `Sources::step` in the island step. The consumer resolves `if_stopped`. `LayerRun::advance` and `fire` return exited states: a state exits
  when the cross-fade out of it ends; an interrupted fade's destination exits at once, its source when the new fade ends.
- `civbb-anim`: curve binding, clip sampling, state machines, blend trees, Write Defaults, built-ins, behaviours,
  humanoid muscles and constraints (ADRs 0007 to 0011, 0014, 0018, 0019). Muscles default to 0 (Unity's default
  human pose) and Write Defaults off never holds them; exit times up to and including 1 recur every cycle, one above 1 is asked once (ADRs 0056, 0318), a transition fired at its exit time starts with the overshoot elapsed; the first update advances like any other. ADR 0211 has the rules of transitions (default state at the start, what interrupts a fade, exit times of a destination an update late) and of `junctions`, the ways into and out of sub-state machines (`machine.rs`); `crates/pipeline/tests/machines.rs` compares them with Unity; instances start entries at `Entry::default` (`Controller::start`; the expression default for lowered Unity content,
  #85) and Write Defaults restores a curve-written entry to `Entry::rest` (the animator default, ADR 0095) and platform
  values standing on the ground (`action::at_rest`, `Instance::set_platform`, ADR 0055). Material slots swap per island
  (`Target::MaterialSlot`, `Island::submesh_materials`, a per-submesh override in `MeshData::draws`; ADR 0059).
  Mirrored states and blend tree children map muscles as Unity records (`muscle::mirror`, exclusive or; ADR 0060). `civbb-dynamics`: PhysBone chains as the SDK
  steps them (ADR 0049, 0068: fixed 1/60 s steps counted in f32, between them the shown direction blended from the
  last step towards the frame's by `r / (1 - pull (1 - r))`, steps against the pose interpolated from the last step's,
  colliders from the last frame's, ADR 0074; with `MultiChild::Ignore` a branching bone doesn't turn and its children are `Rig::fixed` to it, ADR 0267; versions 1.0/1.1, simplified and advanced
  integration, immobile, limits with their rotation composed `qz qy qx` as the SDK does (#108), segment colliders;
  the avatar's `global` hands and fingers on chains whose `touch` lets them, and as `visitors` other avatars', ADR 0256; an author's global colliders count like hands, ADR 0264) with grab/pose (ADR 0015's, unverified; `solver/grab.rs`, used as "Grabbing bones" below says; outputs written to their entries before the next frame's animator update,
  as receivers are), and contacts with the
  cross-avatar grid broadphase (`contact::step`/`step_with`, ADR 0017): sphere, capsule and box shapes, face proximity, the
  component's node apart from the root transform, Proximity from a sender's second frame (ADR 0047). Format v13
  (`rebake` ADR 0046, contact shapes ADR 0047, PhysBone `version` ADR 0049, `Toon::light` ADR 0050).
- Chains below mirrored, uneven and zero scales (#254, ADR 0192): `dynamics/src/world.rs` gives nodes at or below such a scale a `Shape`
  (3x3, what the pose's rotation leaves out); `Place::{vector, point, local}` go through it, all other nodes take the old path bit for
  bit. `State::write` turns such bones in their parent's space. A bone whose rest was under 1 µm (`GONE`) restarts at rest. Contacts
  keep their last centre as an `Option`: off or new means no speed. Contacts at or below such
  a scale take centre and axes from the node's matrix (`Participant::drawn`, ADR 0200); sizes use the absolute X scale.
- Whole-number entries (#269, ADR 0199): `action::held` gives the type an entry holds (float with an int range: int; `Int 0..1`: bool);
  pass it to `coerce`, never `Entry::kind`. Halves round to even, `Entry::encode` too; a driver's Copy to an int rounds down.
- Speeds, cycle offsets, normalised durations and simple directional trees follow Unity with their edge cases (ADR 0183): a negative
  speed or time scale samples backwards while time runs on, a negative speed parameter runs time backwards. Additive layers add
  to the default or to what lower layers of their group hold (ADR 0184).
- Write Defaults (ADR 0185, recorded, #263): each group evaluates alone (`GroupPose`) and is then stacked (`mix::stack`). `mix::Fill` is
  what a source gives slots it does not animate: default, held, passed through, frozen. Values are held only while a Write
  Defaults off motion plays, in its group, by its weight; such a motion in an upper group overwrites unmasked slots of lower ones.
  `Memory` is a layer's last output, for freezing states and interrupted fades. Entries are written every frame by the groups
  that animate them (`Controller::entries`). Known differences are listed in the ADR.
- A layer that plays a clip with muscles writes the whole human pose its mask passes, muscles without a curve at 0 and the body
  pose at rest (ADR 0194, #264; `Controller::poses`, filled in `Mixer::layer`). Additive layers add only their clips' muscles. A
  motionless Write Defaults off state writes that pose too: what its layer wrote, else 0 (ADR 0262). FX layers with muscles or such a state
  get an empty body mask from the importer where FX has none, as in VRChat (`unity_clip::vrchat_layers`). The importer sees the SDK's clips
  empty: `defaults::apply` takes the body parts from an FX layer that plays a clip it fills, with or without a mask of its own, unless the first has one of the
  author's (`mask_fx`, ADR 0334, #405).
- Additive layer groups (ADR 0197, #265): `LayerGroup::blending`, set by the importer for a group named `Additive` that has layers. It
  evaluates like any group, then `mix::stack` adds its values as they are (no reference pose). Its body pose starts from zero
  (`Controller::rest`). `Goldens.cs` cases take `groups` (`additive`, `weight`), node `position`, and rotation, scale and `~RootQ` keys.
  Switches (node, renderer, constraint) go through `civbb_anim::on` (|value| > 0.001). Additive layers measure from
  `Clip::reference_time`. Material slots are replaced, never blended (`Mixer::give`, `mix::put`). The exporter lets the body pose past
  the mask of a controller's only layer, except in Gesture and FX. Golden keys: `.enabled`, `.slot`, and `reference` on a clip.
  Remaining differences from Unity: ADR 0205, without its last (a tree's length divides by its weights' sum up to 1, #283).
- What validation bounds in a stranger's avatar (#245, ADR 0179): unit rotations (the importer normalises others), offsets up to
  1e5, scales up to 1e4, settings up to 1e6, and a cap on every list that costs time per frame (`Caps`, table in
  `docs/spec/README.md`; checks in `validate/dynamics.rs`, `validate/animator.rs`). Clips can still move bones to any number, so IK,
  solver and contacts must not `clamp` with computed bounds. All chains of an avatar share 16,384 particles; a contact over more
  than 27 grid cells is compared with every other. `crates/client/tests/hostile/avatar.rs` is the avatar with some of
  everything, shared by the gate test and the fuzz target `avatar_run`. An avatar at the caps still costs up to 74 ms a frame.
- Things in the client (#298, #299, ADRs 0222, 0225): `view --items <dir>` (with `--key`; needed without a node), `Runtime::add_toys(Option<Folder>)`.
  `net/things.rs`: `Things`, the node's table as told (`Network::things`; forgotten at `Joined`, `settled` once the snapshot is through);
  `Network::ask(Request)`; more than 128 ids at once end the connection (`net/link.rs`). `toys/alone.rs`: the table without a node.
  `toys.rs`: resource `Toys`; `things_system` (`Avatars`, after `islands_system`, which leaves out islands with `Toy`) reconciles what is
  shown, places it by `Island::wrist` of the holder or the ground and steps it; `sync` (between frames, own `Library` in `Runtime::toys`) spawns
  and despawns, a plain box (`civbb_corpus::items::unknown`) for what is missing or untrusted; `marks_system`. `toys/reach.rs`:
  `reach_system` (`PosesIn`, after the player's and headset's): a `Grasp` per hand with what it wants, the target, put down (ray down),
  spawn in front. `toys/arm.rs`: `arms_system` after it raises the arm that holds something
  (`Island::reach`), only without `Trackers`; head and wrist go into avatar space by `Island::stepped`, where the last step
  stood, so a moved or turned body brings the arm along in the same frame. `toys/shape.rs`: grip for a hand of any size. `toys/marks.rs`: rings, drawn by the overlay in world space.
  Dressing another (ADR 0244): `net::things::Dressing` per player in `Things::dressing` is what the node says; `toys/wear.rs` `Dresser`
  keeps what the player decided about each and sends `MayDress` until the node agrees, while that player is there. `wear::dress` puts
  on; the menu is Items > Wear > Others (`menu/dressing.rs`, one page of four buttons per player), and the root's Items entry says who
  asks. Test `tests/toys/dress.rs`.
  Worn things (ADR 0225): `body.rs` measures an avatar's parts once at rest (`Model`; rays against the visible triangles of the head, chest and
  hips, medians so that hair and ears don't count), `Island::part(Part)` has them after a step (width as the scale), `toys/wear.rs`: `worn` (item
  on part), `put_on`, `Dresser` (dials, a request every 0.3 s until the node has it). `Toys::remembered` has how each item was dialled per
  part: it sits so when put on again, and is kept across starts. `Island::hide_all`: on the player's own
  head or face, drawn only in a mirror while `hide_head`. In VR a touch takes it off the head; all else is the menu's page "Wear".
  `civbb_corpus::heads::headed(size, width)`: avatars with any head.
  `menu/items.rs`: the page, only while there are items. Input: `Input::take` (Q/R, `LeftTrigger`/`RightTrigger`), `Input::grips` (VR,
  closed at a squeeze of 0.5, open below 0.3). Tests: `tests/toys.rs`, `tests/alloc.rs`, `tests/node_lies.rs`. Not yet seen in a headset.
- Grabbing bones (#261, ADR 0266): `grabs.rs`, added by `add_toys`. `grab_system` (`PosesIn`, after `reach_system`) decides what the own
  hands hold (VR grip edges; desktop `take` that no thing used, the bone looked at; Shift or the trigger poses) and asks the node; the own hold
  shows before the answer. `hold_system` (`CrossAvatar`) pulls every held bone to the holder's palm: the lower `(player, hand)` wins a chain,
  `Safety` refuses with `ShakeOff`, `Permits` rules too, and so do the chain's own `grab_filter` and `pose_filter` {own, others} (#335, `Island::lets`). `Grabs::asked` is what a frame asked. Tests: `client/tests/grabs.rs`,
  `dynamics/tests/grab.rs`; the first ends with two clients over a real node. Desktop: in orbit view no bone is looked at;
  another's bone that is looked at comes before a thing that is only near, one's own after it (`Grabs::looked_at`, ADR 0268).
- Room to move (#248): growing (`=`, Bigger, another avatar) only where `WorldMesh::grown` finds room: pushed off walls, refused under
  a ceiling (in a seat: at its exit), else eye height and scale stay; the menu sets `Input::resize`. A seat ends the floor pose
  and flight and neither starts in one (`player_system`); whoever gets up stands. Below the world (ADR 0182):
  `spawn::return_system` (`PosesIn`, before `vr_system`) puts a player `spawn::FALL` 20 m below `WorldMesh::lowest` at
  `spawn::place`, offline as player 0, else (no spawn, no free ground) at the origin. Dynamics have no teleport handling.
- The VR body and head steering follow `vr::facing` (#248): the look's yaw, with the head's up axis weighing in the steeper it
  looks, so past the vertical (to about 150°) nobody turns round and on the side the level look counts. `Steer::Hand` uses
  `heading`, the plain pointing direction. `Vr::lift` holds the lift and the `Vr::height` it was measured with, and is measured
  again when that changes.
- What is drawn (#256, ADR 0198): `Island::drawn` per mesh: its node is active and its renderer on (starts from `Mesh::hidden`, clips switch
  it; hidden meshes don't merge). `BodyRig` ignores the topmost node's scale; IK converts its goals below an uneven root (`unstretched`);
  calibration and eyes use drawn rest positions (`tracking::rest_world`).
- Start screen (#307, ADR 0229): `civbb-client [--xr] [--data <dir>]` (`main.rs` `run_start`). `start.rs`: `Start`, the state without window,
  network or renderer: in go `write`/`key`/`act`, `answer` and `connected`, out come `items()` (`start/page.rs`, all words) and `order()`.
  `start/work.rs`: a thread for the hub's calls, one at a time. `start/files.rs`: the client's data folder (`data::folder()`) with `device.key`, `hub.txt`, `avatars/`. `start/screen.rs`: the resource `Screen` (form, clipboard,
  worker) and `screen_system`; in VR on the menu's panel. `view/start.rs`: `Viewer::turn` goes in and out between frames with a new
  `Runtime` that takes the `Screen` along, and `Kept` (`Kept::moved`: all is given anew); `start_takes` gives it keys and clicks first. The menu has its entry "Instance" only then. `Gpu::sync`
  keeps what it holds under a key only for the same package, as keys start again in a new world. Tests: `tests/start.rs` (real hub and node),
  `start::screen::tests::pictures_of_the_pages` (ignored; `CIVBB_PICTURES=<dir>`). Not yet seen in a headset.
  Friends (#308, ADR 0239; `start/friends.rs`): pages `Friends` and `Friend`, from the start page and an instance's. Whether one is in an instance
  is `Start::inside`, not the page; a join's `Ready` counts only while `going`.
  Blocking (#326, ADR 0245): "Block" on a friend's page (two presses); page `Blocked` (`start/blocked.rs`), from `Friends`, lifts.
  Owner and moderators (#318, ADR 0243; `start/rule.rs`): pages `People` and `Person`, told who is there by `Start::there` each frame.
  Whom only the hub names (ADR 0249, `Ruled::inside`) is "here a moment ago", with "Kick".
  Opening an instance's page reads it anew (`Job::LookInside`), so `Start::inside` follows a role or lock given since the join.
  Avatars (ADR 0240; `start/avatars.rs`): page `Avatars`; the choice is `Settings::avatar`. `Screen::wear` holds what is wished and not
  worn yet, `Screen::plain` the plain avatar (`Screen::instance` takes it out of the `Config`); `Viewer::dress` (`view/start.rs`) puts it
  on, loaded by the `Library` that shows the others.
  Uploading (#338, ADR 0273; `start/upload.rs`): a dropped file or a typed path, `Start::upload`; read, version-checked and sent on a
  thread of its own (`civbb-upload`), one at a time, outside `Start::waiting`. "Remove one" removes any but the chosen and the plain one.
- Safety (#327, ADR 0246): `safety.rs`, the `Safety` resource made by `add_network`. A hidden account (`hide`) gets the
  placeholder (`remote::sync`); "Friends only" (menu page "Safety", desktop P) gives strangers no island, so no sounds,
  contacts or things in hand, and gain 0 in `voice::place_system`; the voice page still lists them. Friends come from the
  hub (`add_friends`), none without an answer. `contacts` (Everyone / Friends / Nobody, kept in the settings) rules remote
  senders on the own avatar's receivers, on top of the `Permits` hook.
  Block: a player's voice page ("Yes, block"), `Safety::block`, a thread per call; only the node parts the two, the client
  hides nothing itself. Who left stays listed as "gone" until the menu closes.
  Personal space (#329, ADR 0248): `Safety::space` (0 to 2 m, 0 off) and `friends_too`, on the page's "Personal space"
  sub page, both kept. `safety::space_system` (`Avatars`, after the islands') sets every remote island's `faded` from the
  own head's distance to the other's body (root to head); a held or worn thing takes its holder's (`things_system`).
  Names, voices, sounds and contacts stay.
- Nameplates (#328, ADR 0247): `nameplates.rs`, made by `add_remotes`: in `Extract` a plate in the world over the 32
  nearest other players shown (`Names::of`, else "Player N"), whole to 15 m and gone at 20 m, over everything like the
  talkers' marks, not in the mirror. Glyphs are the menu's `Text`; laid out anew only when `Text::generation` changes. "Names"
  on the Safety page switches them off (kept).

## Audio (`civbb-audio`)

- `benches/late.rs` (#303): how late threads like the callback and the client's voice thread end their rounds, per scheduling class, on an idle and a full
  PC. In the audio class at most 3 ms, also beside two builds and a GPU at 100 %.
- ADR 0158, 48 kHz stereo f32. `mixer::mixer() -> (Control, Mixer)`: `Control::add(Spec { stereo, normalise, spatial,
  capacity }, gain) -> Option<Source>`; `Source::push` (whole frames that fit), `room`, `queued`, `set_gain` (atomic, 0 to 4, ramped
  over a 480-frame block); a dropped source plays out. `Mixer::render(&mut [f32])` is the callback: no allocation, frees
  go back to `Control` through a ring (`tests/alloc.rs`); 64 sources, later ones wait. `level.rs`: `Normaliser` (voice to
  -20 dBFS RMS, at most +12 dB, held in pauses), `Limiter` (look-ahead 2 ms, `DELAY` 95 frames, ceiling -1 dBFS).
- `device::Output::start(mixer, report)`: thread `civbb-audio` holds the cpal stream on the default device, reopens it
  when cpal ends it (WASAPI: `StreamInvalidated` on a new default), steps the mixer by the clock without a device, retries
  each second; `latency()`. The callback thread joins Windows' "Pro Audio" class.
  Loopback check (audible): `cargo test -p civbb-audio --test all device:: -- --ignored --nocapture` (440 Hz back, 32 ms).
- Voice (ADR 0161): `opus` (ropus 0.12.18; any bytes decode to one frame within ±1, a panic ends that voice only),
  `capture` (microphone to 20 ms mono frames), `resample`, `playout` (jitter buffer), `speaker` (packets to mixer source,
  `fill` every 5 ms outside the callback), `device::Microphone` (follows the default input).
  Guard (ADR 0176): `level::Guard` in `Speaker`, between decoder and `lips`: while the codec is unsettled (5 s after a
  concealed, refused or skipped packet, at a voice's start, after each frame too loud) a frame gets at most 3 dB over the
  voice's recent loudest 5 ms. Not in `Decoder`, so clips are untouched. Tests: `audio/tests/guard.rs`.
  The client's network thread runs at `THREAD_PRIORITY_HIGHEST` on
  Windows (ADR 0166), so voice frames are not late when every core is busy.
- Microphone processing (ADR 0187): `audio/src/process.rs`: `Processor::{set, played, process, restart}`, `Parts { echo, noise,
  gain }` (`sonora` AEC3 and AGC2, `nnnoiseless`), on the voice thread before Opus and lips, also while nothing is sent; 19 ms
  and about 0.2 ms of CPU per 20 ms. The reference is `Control::played` (a 0.5 s ring that `Mixer::render` fills after the
  limiter); `Control::device` and `Captured::device` count opened devices, a change restarts the echo canceller.
  `Voice::process(Parts)`: all on through `on_microphone`, none through `Voice::start`, so tests with tones are untouched.
  Toggles in `menu/voice.rs` under Microphone. Tests: `audio/tests/process.rs` (generated voice in `tests/made`),
  `client/tests/voice_controls.rs`. Clocks over 50 ppm apart let echo through now and then. Never heard by a person.
- The voice encoder is always told to expect 5 % loss (`opus::EXPECTED_LOSS`, ADR 0191): 24 kbit/s, pinned in `audio/tests/opus.rs`.
- Voice controls (ADR 0172): `audio/src/lips.rs`: `Lips::read(frame) -> Mouth { viseme, level }`, about 25 µs per 20 ms, on the
  voice thread; `Speaker::mouth`, `set_gain`. `Control::set_volume` (0 to 1, before the limiter). `device::{outputs, inputs}`,
  `Output::choose`, `Microphone::choose`. Client: `hearing.rs` (`Hearing`: volume, earmuffs, per player `other`/`other_mut`,
  `gain`, `distance`; `Devices`), `Voice::{speaking, mouth, mute, set_talk, choose}`, `mouth_system` calls `Island::speak`.
  `talking.rs`: marks above talkers in overlay matrix set `WORLD` (3). Tests: `client/tests/voice_controls.rs`,
  `audio/tests/lips.rs`. Not kept across sessions. Never seen or heard by a person.
- Talk in VR (ADR 0170): `Poses::talk` (held) from the `talk` action (Touch left X, Index either trackpad's force, simple
  left select) or the Vive's shared right pad (`input.rs` `Pad`: a click beginning at y >= 0.3 talks, else it is use);
  `vr_system` ORs it into `Input::talk`. `microphone.rs`: `microphone_system` (after `voice_system`) puts
  `Voice::microphone()` (`None` with talk off) on `Overlay::microphone`; `gpu::overlay` draws the icon in matrix set
  `AHEAD` (2), one plane 1 m ahead of the head for both eyes. `Voice::pause` while the XR session is idle. Never seen in a
  headset.
- Position (ADR 0165, our own filter instead of Steam Audio): `spatial.rs`: `Source::place(Place { towards: [right, up,
  back], gain })` for `Spec::spatial` sources, one atomic word, silent until placed, faded over 10 ms; one 136-tap FIR per
  ear in the callback; stereo is mixed to mono. `Falloff { near, far }` is the gain by distance, worked out by the caller;
  `WorldRules::voice` holds the world's (2 m, 25 m). `build.rs` makes the 36 x 13 x 96 table (left ear, right mirrored)
  from the SADIE II data crate; `ear.rs` (sphere delay) is shared by both. Client: `voice::place_system` (`Step::Extract`)
  places remote voices at `Island::head()`, heard from the headset or camera; `Voice::place` hands them to the voice
  thread. A player without an island (no pose yet) is not heard. Cost: `cargo bench -p civbb-audio --bench callback`.
- Avatar sounds (ADR 0169): `audio/src/clip.rs`: `Clip` (Opus packets as they came), `Player` (`set`, `fill` every 10 ms
  outside the callback, at most 4 packets each, each packet held to a voice's loudness, gapless loops, speeds 1/16 to 3).
  Client: `sounds/sources.rs` (state per source, stepped at the end of `Island::step`, read by `Island::sounds`),
  `sounds.rs` (`sounds_system` in `Extract` picks 4 per avatar, 8 of the world (`PER_WORLD`, the island with id `u64::MAX`) and 16 in all by gain at the ear; `Band` plays them on
  thread `civbb-sounds`, tests step it by hand). `AvatarSounds::volume` is the user's, 0 off; `view --avatar-sounds`.
  Mixer sources: 24 for avatars (`MIXED`), 40 for voices. `Control` is cloneable. `Spec::spatial` is 0 to 1.
  `Package::sounding` and `Model::with_clips` carry the clips; without them an avatar is silent. Curves drive volume, pitch and enabled (ADR 0263,
  target `Audio`): an animated property takes the slot value in every step, after the audio events (`Model::driven`); the
  importer types dialect 1's `AudioSource` `Component` curves onto the node's first source. Other fields are dropped. Scripts (#351): `Island::sound_event` (events for the next step, after the animator's), `one_shot`
  (beside what its source plays, follows its volume and pitch, ends with its clip or when the source is off; a stop does not end it) and
  `play_at` (a point, Unity's default source); at most 32 such shots an island, the oldest goes. Doppler (ADR 0195): `sounds/doppler.rs` (median of 5 frames, smoothed over 0.1 s, at most half up or down), one per source in
  `Sources`, fed by `Island::listen` from `sounds_system`; the listener is the player's head bone, not the camera. The clip's place stays
  with the clock; `Play::behind` keeps an ended clip until its end is heard. `Player` glides to a new speed over a packet;
  `Resampler::retune` ignores cutoffs within 2 %. A speed that changes all the time costs 149 µs per stereo sound and 10 ms, a steady 1 costs 50, 3 costs 114. Local package check: `CIVBB_PACKAGE=.. CIVBB_KEY=.. cargo test -p civbb-pipeline --test
  sounds -- --ignored --nocapture` (absolute paths).

## Script host (`civbb-script-host`)

- ADR 0278 (on 0276): a world's scripts as one core Wasm module, untrusted. Compiler: `tools/script-compiler` (ADR 0279).
  `Host::new(Limits)`, `Host::load(wasm, cache dir)`, `Actor::new(host, loaded, Scene, seed)`, `start`/`update(Frame)`.
- Interface `civbb:world@0`: flat imports with numbers only, listed in `crates/script-host/api.txt` (written from the table in
  `api.rs`; `CIVBB_BLESS=1` rewrites). A handle is object index + 1, checked on every use; strings are UTF-16 in the module's
  memory. Exports: `memory`, `start`, `update`, `player_event`, `event` (ADR 0290: `Frame::events`, before the update, within its limits; the client
  raises `Interact` and the four pickup ones), `wants` (object handle to a bit per `Event`; `Actor::wants`).
- Components (ADR 0291, `components.rs`): `Scene::with_components(kind masks, asset list)`; property table `Property`, material
  values by name, blend shapes, texts, `Deed`s. An asset's handle is `1 << 30` + index + 1. The host's side uses
  `Components::set`/`get`; scripts' writes come out of `take_changes` (state, once each) and `take_deeds`.
  Holding (ADR 0303): kind `Pickup`; `Holder` and `Hand` are `Property::is_hosts` (scripts read them, `set` refuses them);
  `drop` gives `Deed::Drop`; `Frame::moved` (local transforms) and `held` (all of them) go in before anything runs and are
  no changes of the scripts'.
- The client fills them from the world's list (`client/src/scripts/scene.rs`, which also sorts each write) and shows
  renderers, material slot 0, mesh swaps and blendshapes (`island/scripted.rs`) and lets the player through colliders
  that are off or triggers (ADR 0296). Material values set by name show on every renderer of the material
  (`scripts/paint.rs`, ADR 0311; per island own records, `Island::paint`, `gpu.rs`), but not on a renderer whose materials
  an animator moves. Said once, not shown: texts, rigidbodies, probes, box and sphere sizes, material values under a name
  the list lacks or of another type (each name on stderr), one mesh wanted by two objects. Sounds go to the island's
  sources (`scripts/sound.rs`).
- Players and owners (ADR 0295, `players.rs`): every `Frame` has all `players` (none listed: nobody is there), `Frame::owners`
  only the host's changes. The export `player_event` (0 joined, 1 left) runs in `update` before the events, `start` tells
  nobody. Out come `Actor::take_owners`, `take_speeds` (the local player's 4 to 8) and `Deed::Pulse`. Another player's speeds
  read as the defaults.
- Synced fields and network events (ADR 0297, `sync.rs`): the exports `scripts`, `object_of`, `sync`, `save`, `load`,
  `receive`, `owned`, each of which may be missing. `Actor::scripts` and `save` run between frames, within an update's limits.
  `Frame::states` and `received` go in before the events; `take_requests` and `take_sends` come out. A send to oneself (and
  to the owner, where that is oneself or nobody) the host delivers in the next `update` itself; at most 256 sends a frame.
  `owned` runs in `update` for owners that changed from somebody to somebody else.
- A module over a limit (`Limits::default`: fuel, epoch time, memory, table, stack, log) or with a trap is stopped for good
  (calls may be 1 s late altogether, `Limits::slack`, ADR 0327)
  (`Stop`). The cache holds machine code: the user's own folder only, never from the network.
- In the client (ADR 0281): `client/src/scripts.rs`, resource `Scripts`, one thread per world, added by `Runtime::add_world`
  in `Step::Scripts`; `Package::scripted` with a `Module`; `Island::set_node`. The test world with a turntable is
  `civbb_corpus::scripted()` (module `tools/corpus/src/turntable/`, command at `TURNTABLE`). Input (ADR 0283):
  `client/src/controls.rs`, resource `Controls`, Unity's key numbers, button and axis names. Collision follows
  what they move and hide (ADR 0285, `collision_system`); what is off at rest blocks once a script shows it (#347). That they
  do not run is said once before the player's eyes (`nameplates::note_system`, #344). Pressing (ADR 0293, `press.rs`): the
  scripts' thread asks `wants` once at load; E (desktop) or a hand's trigger or pinch on what `WorldMesh::hit` meets (3 m) rings it
  (`Overlay::presses`) and sends `Interact`; the test world's button (`Button.cs`) stops the turntable, and so does its remote (`Remote.cs`, a pickup on node 6, its
  stand node 7) from the hand. In the headset a trigger and a closing hand also mean what their ray passes
  within 8 degrees and in sight, and keep it 0.3 s (ADR 0331, `aim.rs`); a hand at hair takes no pickup meant so. Not there:
  input events. Pickups are held (ADRs 0303, 0306; `pickups.rs` what each hand means, takes, uses and carries,
  `scripts/holding.rs` what is held and what the scripts hear, `Island::carry` in `island/scripted.rs` the placing; a bare
  closed hand uses by bending its index finger after it was straight): at or
  below a pickup only rays meet it (`controller::Meets`); a skinned pickup can't be taken, by ray or touch (`Ringed` leaves
  skinned meshes out, other than ADR 0306 says). Over the node, taking owns (`Wire::took`); a hand lets go when a script gives
  the object away (the script's place for it then counts), or when 1 s after the take the node says it is another's. Others see nothing move by the hands alone. Players (ADR 0299, `scripts/players.rs`): who is there with number, master,
  name, VR and places; speeds (`player/speeds.rs`) and controller pulses they set count. Over the network (ADR 0298):
  `scripts/send.rs` (thread: what to save and send, kept bytes), `scripts/wire.rs` (main: what goes into a frame, `scripts/outbox.rs`).
  The master is the node's; without its answer within 5 s the scripts run alone. `Scripts::lines`/`press` for tests
  (`tests/shared_scripts.rs`). A call brings its script's owner and state with it (ADR 0310),
  except under load; a network event sent into a dead line before the loss showed is lost; an owner the node
  never answered is given out again after the rejoin unless it names a newer one (`Shared::unheard`), and the state follows.
  A client whose scripts have stopped stays a member: as master its continuous objects freeze until somebody takes them.
  The node gives a member its own state back once if it had told it another in between.
- A world's file: `package::load_world`, `civbb-client view --world-file <w.civpkg> --key <keys>` (ADR 0284).
  Its `scripts.assets`/`objects` (ADR 0294) come from the GLB's `X_scripts` (`gltf_import/scripts.rs`), and `scripts.names` (ADR 0311: what Unity's property names mean for those materials, applied by
  `civbb_anim::material::give`); compiler stages keep
  the listed materials, textures and skinned meshes' blend shapes as they are (`tests/world_scripts.rs`).
  Meshes a script can see get tangents if a material it can name has a normal map (`gltf_import/tangents.rs`).
- Fuzz target `script_module`; its generator is `tests/generate.rs`. Cost: `cargo bench -p civbb-script-host --bench calls`.

## Network (`protocol`, `node`, `hub`)

- Stopping (ADR 0277): the program stops on Ctrl-C and SIGTERM through `Node::stop` (close as "node closing", wait at most
  1 s; instances are not closed, so clients come back). Tests `tests/stop.rs`, with `joins_a_node_elsewhere` (ignored;
  `CIVBB_NODE_ADDR`, `CIVBB_NODE_CERT`) to check a node that runs somewhere.
- Voice (ADR 0159): `ClientDatagram::Voice { seq, time, frame }`, `ServerDatagram::Voice { player, .. }` (`MAX_VOICE` 160
  bytes). Node `voice.rs`: `choose` (12 nearest talking within 25 m, hysteresis), called by `instance::listen` when someone
  starts and every 100 ms; `Event::Voice` forwards at once; `relay` leaves `voice::ROOM` of the datagram queue and starts
  each tick with another sender; `Rate::at(distance, speaking)`. `validate::VOICES_PER_SECOND`. Tests `tests/voice.rs`
  (one through a slow UDP line). Client: `Link::voice()` gives a `Line` (once) to the `civbb-voice` thread in
  `crates/client/src/voice.rs`, so voice bypasses the frame loop. `seq` counts only sent frames: time without count is a
  pause, a gap in both is loss. `--voice push|open`, key T; sets `Voice` and `MuteSelf`. About 65 ms capture to mixer on
  loopback (`crates/client/tests/voice.rs`). The voice thread owns the mixer's `Control`; #226 has to share it.

- `civbb-protocol` (ADR 0137, spec `docs/spec/protocol.md`): hand-written bounded canonical codec
  (`wire::Reader`, varints minimal, no trailing bytes), `ClientControl`/`ServerControl` framed on one bidirectional
  control stream the client opens (`frame`, 16 KiB max), `ClientDatagram`/`ServerDatagram` (poses and acks).
  `pose` (ADR 0139): integer-quantised `Pose` (root, heading, 7 goals, 4 bends, fingers, eyes (ADR 0177: `Option<Eyes>`,
  2 x `i8` in half degrees and the lids as `u8`, 3 bytes only while tracked), look, `aside` (ADR 0333), `Platform`, params
  ≤ 128 B), `Update` carries changed fields against the state `back` updates earlier (0 = full), `pose::Sender` /
  `pose::Receiver` keep 64 states; sizes 153 B full 10-point, 122 moving, 57 3-point, 46 desktop (with the 4-byte
  sample time, ADR 0148). `Ping { time }` / `Pong { time, server }` on the control stream; pose datagrams and the
  snapshot pose carry `time: u32`, the low bits of the server time in µs at sampling. ALPN `civbb`; `negotiate` accepts `OLDEST..=VERSION`. Golden bytes and a
  mutation test in `tests/golden.rs`; fuzz target `protocol_decode` (decoded messages must re-encode identically).
- `civbb-node` (ADR 0138, AGPL-3.0-only): `Node::start(Config)` on a Tokio runtime, self-signed dev certificate
  (`dev::server_config`, `dev::client_config` for test clients, server name `localhost`); `connection::serve` per
  client, `instance::run` actor per instance (fixed at start): applies each player's updates as
  they arrive; `instance::relay` on a 60 Hz tick sends each player the `Ack` of its newest and, per sender, the newest
  pose if due, encoded against that receiver's `ClientDatagram::Ack`s (`interest.rs`, ADR 0156: 30 Hz to 10 m, 15 to
  25 m, 5 beyond, 15 % hysteresis, slots per pair; no tick while nothing waits); a full control queue disconnects.
  Seats (#267, ADR 0213): each join carries the client's `SeatKey` (`protocol::seat`, one per `Link`). `instance::run` gives a player
  back to its key, on a node of a hub to its account; the old connection hears `Refused(Elsewhere)` (`Joined::over`). A lost line
  (`TimedOut`, `Reset`, closed by the node) sends the `Leave` only after `connection::GRACE` 20 s. Events carry a `Seat` (player and
  join), so what a replaced connection says counts for nobody (`sits`). `manager::Seats` are taken by the instance, and held by its
  `Player`. `PlayerJoined::who`: `Identity`, the account or a hash of the key. Tests: `tests/seats.rs`.
  Avatars and the join snapshot (ADR 0141): `AvatarId` = 32-byte BLAKE3 of the package manifest's CBOR bytes;
  `ClientControl::Avatar` after the join and on change, kept per player, announced as `ServerControl::Avatar`;
  `PlayerJoined { player, who, avatar, pose }` (flags byte) is the snapshot, its pose a full update from the newcomer's
  relay sender (client applies and acks it like a datagram); live joins carry no pose. Tests:
  `tests/loopback.rs` (join, relay, leave, drop, refusals; `receivers_hear_senders_at_rates_by_distance` holds its counts
  against the times at which the poses were sent, not against three seconds, #232). The node's integration tests raise
  their process priority (`tests/client/mod.rs`, `prioritise`); a new test file with a client of its own must call it.
  Validation (ADR 0146, `validate.rs`): token buckets per connection (poses 40/s burst 60, ack entries 40/s per
  max player, avatar changes burst 5 then 1/s, held with the newest winning); `in_range` per update (goals and bends
  within 8 m of the origin in avatar space; who shows the avatar holds them and the eye height to it, `remote::drive`, ADR 0265; fingers, pitch, gestures, tracking type,
  viseme, flags); the instance `peek`s a pose, drops root jumps over 50 m/s + 2 m unless a teleport is left (3, one
  per 2 s), then `keep`s it; acks of unknown players or never-sent updates are spoofed. Drops are unacknowledged
  and never relayed; malformed and out-of-range ones and times ahead of the clock are strikes (20, one forgiven per second, then
  `Refusal::Protocol`). `Node::dropped()` gives counts per reason. Flight (ADR 0147): `Config::flight` (`serve
  --flight`, off by default; the client's test world flies, so manual tests need it); without it `validate::Climb`
  drops poses whose height minus horizontal path rises more than `(0.46 + 0.3) × scale + 0.5 m` above its lowest
  (scale = eye height / 1 m, at least 1); the first pose and teleports restart the climb. A rise past it after
  `validate::SILENCE` (0.5 s without any pose, #292) or a lost line costs a teleport instead. Where a player in the instance
  runs a script module (`World::runs`), floors may carry one up at `validate::RIDE` (5 m/s, not saved up while standing),
  and a faster rise costs a teleport and counts as `speed`, not `flight` (ADR 0309). Catches rising steeper than
  45° only (no world geometry on the node). Tests: `tests/validation.rs`.
  Limits (ADR 0149): `connection::transport()` (one bidirectional stream, 64 KiB windows and datagram queues), `JOIN`
  (5 s outside an instance closes the connection), connections capped at capacity + 64; relays share one `Arc<Pose>`
  (`pose::Sender::share`).
  Hostile clients (ADR 0178): joins 3 at once then one per 4 s per connection (`validate::JOIN_BURST`, only successful ones
  count; past it `Refused(Denied)`, the connection stays); a control message that waits `connection::UNREAD` (10 s) for room on
  the stream closes the connection (code 2); goodbye at most `LINGER` (2 s), the seat is freed before it; `instance::listen`:
  no pose, hears nobody (poses still come as if near). Tests: `tests/hostile.rs`.
  Per address (ADR 0251, `addresses.rs`): every address is validated by a Retry first; an IPv4 address or IPv6 /64 holds
  `Limits::connections_per_address` (32, also as many new at once, then 1/s), else QUIC's CONNECTION_REFUSED. No exemption
  for loopback: who joins more from one PC (tests, `benches/load.rs`) sets it.
  Connection ids are 8 random bytes, not quinn's hashed ones, because a Retry may give one in use (#366).
  Congestion (ADR 0175): `congestion::Trickle`: Cubic plus two packets per 200 ms without an acknowledgement, 50 steps at
  most, so a line that lost everything is noticed to work again.
  Clock (ADR 0148): `civbb_node::Clock` (µs since start, `Node::clock()`); pings answered after the hello (burst 5,
  2/s, else `Rate`); `validate::on_time`: a pose or voice frame over 1 s late is `Stale` (no strike), over
  1 s ahead `Range` (strike), ADR 0171; the instance relays each pose's time
  and keeps the newest for the snapshot.
  Manager (ADR 0157): `Node::manager` (`manager::Manager`: `open`, `close`, `instances`, `players`, `metrics`) with
  `Limits { instances, players, egress }` (seats are semaphore permits; egress measured over 3 s refuses joins and new
  instances); `Event::Close` ends an actor, its connection tasks see the queue close and send `Refusal::Closed`.
  `admin::serve` (axum, bearer token, routes in its module doc) and `admin::request` (the CLI's client);
  `metrics::Metrics` (drops, wire bytes counted once a second by each connection's `Meter`, tick histogram). Binary: `settings.rs` (TOML + flags,
  `node.example.toml`), commands `serve|instances|players|open|close|metrics`. Tests: `tests/manager.rs`; the shared test
  client is `tests/client/mod.rs`.
  Load test (#190): `benches/load.rs`, numbers in `docs/load-test.md` (80 players: 10.5 MB/s, 0.38 cores; one crowd
  16.6 MB/s, #219).
- Blocks on the node (#324, ADR 0245): `PUT /accounts/{account}/blocks {changes, accounts}` (that account's own list). `Manager::block`
  first keeps it in `Seats::blocks` (`blocks.rs`, for who joins; forgotten after 2 x `LIFE`), then tells every instance (`Event::Blocks`).
  `instance.rs`: `Player::apart` (symmetric) filters joins, leaves, avatars, poses, voice and, in `tell_change`, things
  (`Change::seen_by`); requests about a hidden thing or a player apart do nothing. Tests: `tests/apart.rs`, `blocks.rs`.
- Things (#297, #299, ADRs 0217, 0225): `protocol::thing` (`Item`, `Thing`, `Spot`, `Grip`: the wrist frame is in its doc, `Request`),
  `ClientControl::Thing`, `ServerControl::{Items, Things, ThingsGone}`; rules and limits in the spec's section Things. Node:
  `items::read` (heads of the `.civpkg` in `items` / `--items`, at start; by `Package::peek`, items only) fills
  `Config::items`; `things.rs`: `Table` (pure: `ask` gives `Err` for who asked, `leave`, `all`, `news`: what changed since the last time), `Stand`
  (reach), `is_host` (loopback); `instance::run` calls it and tells all the `news` every `TELL` (3) ticks at most, and before a
  `PlayerLeft` (#304). Without items nothing new is sent. The snapshot is one message each. Tests: in
  `things.rs`, `node/tests/things.rs`. The client's side: "Things in the client" under Runtime.
  Worn (ADR 0225): `Spot::Worn {by, part, adjust}`, `Request::Wear`, one thing per `Part` and player, only from the wearer's own hand; `Adjust`
  is bounded by its encoding. It stays through a loss with a kept seat; who leaves for good drops others' things.
  Dressing another (ADR 0244, wire 8): `node/src/dressing.rs` `Leaves` by (dresser, wearer): `AskToDress`, `MayDress`, `Dress` (checked
  against it in `instance.rs`, the rest in `Table`: own hand, nobody waiting, free part, the two meet). A refusal or withdrawal stays for
  the stay; `ServerControl::Dressing` tells both on a change and who joins; it ends at `remove()`, not at a lost line.
  Grabbing (ADR 0266, wire 9): `node/src/grabs.rs` `Grabs`, hold by (holder, hand), one hand per chain. `instance.rs` `grab` checks presence,
  apart and reach and tells `Grabbed`/`LetGo` at once to all who are apart from neither side; also in the join snapshot, after a block ends,
  and `LetGo` before a changed `Avatar` or a parting's `PlayerLeft` (a leaver's by `PlayerLeft` alone). Rates: two buckets in
  `connection.rs` (grab; let go and shake off). Tests: `grabs.rs`, `node/tests/grabs.rs`, `tests/apart.rs`.
- Client side of shared scripts (ADR 0298): `net/shared.rs` `Shared` on `Network`: the node's answer, owners, waiting states and calls, bounded; `take()` gives what is new once the node has answered. `Network::share(hash)` names the
  module at every join, `Network::script(request)` asks. Tests: in the file, `client/tests/shared.rs` (real node). The scripts call `share` once they are loaded, with `script::UNSHARED_MODULE` if the module lists no scripts, which a compiled one does only if something in it is networked (ADR 0313).
  World scripts (ADR 0298, wire 10; node only so far): `node/src/world.rs` `World` (pure): the module's hash (the first decides until all
  have left), members in order of arrival (the first is master), `World::alone` (who runs a module without sharing: names `UNSHARED_MODULE` or another
  module than the shared one; counts for `runs` only), owners by object and state by script (4,096, 4,096, 1 MiB; past that new
  ones are dropped), and each member's news. `instance/scripts.rs`: `World` is answered at once (`Owners`, `World`), owners, master and
  states (8 KiB each time, only while half of the queue is free) with the things' tick (`TELL`), `Called` at once after its script's owner and state (`World::ahead`); who is apart is named
  `SOMEBODY`, and `turn` makes it news. A kept seat stays in but gets and says nothing until it says `World` again; who leaves or names
  another module frees its objects, which the others are told. `connection.rs`: buckets `STATE_BYTES_*`, `SCRIPT_*`, `WORLD_*`
  (`validate.rs`). Tests: `world.rs`, `node/tests/world.rs`.
- Client `net` (ADR 0140): `net::Link::connect(Connect { addr, certificate (DER), instance })` starts thread
  `civbb-net` (current-thread Tokio, quinn ring; its own copy of the dev client config, server name `localhost`):
  connect + hello + ping (clock synced before the join) + join within 10 s, then a `select!` over the pose queue (4 deep, `Link::send` try-sends), the
  control stream and datagrams; it owns the `pose::Sender` (acked by `ServerDatagram::Ack`) and a `pose::Receiver`
  per player (the newest applied update per player acked every 33 ms in one datagram, snapshot poses too, ADR 0149), pings right after the join and once a second, and sends `Event`s
  (`Joined`, `Present` (the first pong after the join: the snapshot is complete), `PlayerJoined { player, who, avatar }`, `Avatar`, `PlayerLeft`, `Pose { player, time, arrival, pose }` in
  server µs, `Ended(reason)`; 1,024
  deep, relayed poses dropped when full). `Link::set_avatar` / `Network::set_avatar` (a `watch`, newest wins, sent
  once joined). Dropping the link sends `Leave`. `link::Steady`: a constant 256 KiB congestion window, so a line that lost
  everything does not silence the client (ADR 0171). The node's direction: `congestion::Trickle`, ADR 0175. `tests/stall.rs` has both. On a
  loaded PC (`tests/overload.rs`, #286): what stands in for devices, lines and other PCs runs time-critical, not in the audio class, and
  a run that fails while the PC has no time left is repeated, three runs at most, the last of which counts;
  so does the 30 Hz test of `tests/net.rs`.
  `Runtime::add_network(link)`: `Network` resource (`status`: Joining/Joined(you)/Ended, `players`: `Remote { avatar,
  pose }`, `sent`, `summary()` for the title) and `network_system` in `Step::NetworkApply` (events applied, then one
  pose per 1/30 s of `Dt`, at most one per frame). `net::pose::of(island, player, input, own eye height)` builds the
  wire pose (targets, root, yaw heading, look, fingers, `Player::platform_values`, `pose::pack` of owner-synced
  codes in table order LSB first, cut at 128 B). `view --connect <host:port> --cert <node.der> [--instance <id>]`
  (IPv4 first). `civbb-node` is a client dev-dependency; `tests/net.rs` (packing, 30 Hz to a second client with the
  frame median within noise of a runtime without the network, refusal and closed node end it, the player walks on).
- Reconnecting (#203, ADR 0190): `net::link::run` repeats `session` (`Far` holds what outlives a connection) until `End::Over` or the
  link is dropped (`Ended`: over for good); `End::Lost` waits `pause` (1 to 15 s). `Event::Lost` / `Status::Lost`, then `Joined`
  again. `Network::held`: players from before, dropped after `Network::hold` (5 s), at `Present`, or when numbers start anew.
  `Link::numbering()` / `Line::numbering()` count that (clock behind by more than 1 s and half the ping's round trip, or own number below the last); it triggers
  `Hearing::renumber` and clears the voice thread's speakers. Volume and mute are kept by `Identity` (`Hearing::meet`), so they hold
  under new numbers. The same number means that the node kept the seat (ADR 0213). Tests: `tests/reconnect.rs`.
- `tests/viewer.rs` (#258): two viewers through a node by `view::run_watched`. `load_avatar`, `find_package` and `finder` are in
  `package.rs`.
- Places on joining (#218, ADR 0167): `spawn::place(world, start, id, taken, scale)` gives rings of 2 to 11.6 m around the
  world's spawn or else the origin, facing the middle, on free ground, `CLEAR` 1 m from others. A spawn (ADR 0289, #348:
  `World::spawn`, a node read at rest; resource `spawn::Start`, set by `add_world`) turns the rings by its yaw, rules out
  places with something between them and it, and is itself the place when none is free; `add_player` stands there. `net::place_system` (`PosesIn`, after `vr_system`,
  before `player_system`) moves the player once, when joined, `Event::Present` has come and `Player::island` is set. No
  pose is sent before; `Network::moved` tells the orbit camera. `remote::sync` spawns an island only once a player's first
  pose is here. Tests: `tests/spawn.rs`.
- Remote players (ADR 0142): `Runtime::add_remotes(Library)`: between frames (`remote::sync`, end of
  `Runtime::step`) an island per `Network::players` entry, `RemotePlayer { player, avatar }` (avatar `None` = the
  placeholder, lean corpus), island id `1 << 32 | player`, swapped on avatar change/arrival, despawned on leave;
  `remote_system` (NetworkApply, after `network_system`) calls `remote::drive` (inverse of `pose::of`: origin with
  scale = eye height / own viewpoint, targets, look, fingers, platform values, `remote::unpack` of params only when
  the real avatar is shown).
  Timing (ADR 0148): `net::clock` (`Clock` shared by the net thread and `Link::server_time`, `Estimator`: offset of
  the shortest round trip of the last 16 pongs, `expand` of u32 times); `Link::send` stamps poses with the server
  time. `Remote::buffer` (`net::buffer::Buffer`): poses by sample time, played at `now − delay`; target = 95th
  percentile of the last 64 needs (arrival minus the previous pose's time) + 10 ms, clamped 100 ms to 1 s, slewed
  at +0.2/−0.05 s/s (direct for the first 30); extrapolates ≤ 100 ms then holds; teleports (over 50 m/s × Δt + 2 m)
  step. `Playback::lerp` blends or steps per field into a reused `Pose`, without speed
  once no pose came for 1 s (ADR 0213); `remote::blend` blends float params,
  steps the rest. `remote_system` plays each buffer at `Network::server_time()`. Tests: `tests/jitter.rs`
  (simulated delay, jitter and loss; numbers in the ADR).
  `Library`: `add` packages shown here (by
  `Package::content`), else a `Loader` (`view --cache <dir>` of `<hex id>.civpkg`, `--key`; without a hub
  the viewer copies its own packages there). Content ids: `civbb_format::Package::id()` (BLAKE3 of the manifest CBOR),
  `package::read_named`, `package::generated_id` for corpus documents. The viewer calls `Network::set_avatar` with
  the player package's id. Tests: `tests/remote.rs` (unpack, recorded messages drive an island, two runtimes over a
  loopback node see each other walk, placeholder, leave).
- `Network::receive` applies the waiting events (#248): each frame, and from `Viewer::pause` while the headset is off. A full event
  queue makes joins and leaves wait and stops the network thread, voices included. A lying node (#249, `tests/node_lies.rs`): more
  than `PLAYERS` 512 others or an impossible time (`Estimator::pong` is `None`) ends the connection; poses of players not
  announced are dropped. `Library::tidy` (each `remote::sync`) takes in finished loads and frees packages nothing else has held
  for `Library::keep` (5 min) through `package::free` on the I/O pool.
- `protocol::VERSION` 8, `OLDEST = VERSION` (#257, ADR 0181). `tests/golden.rs`: `WIRE` pins each version to a hash (golden bytes,
  known tags, bounds, steps); a changed wire needs a new version and a new line, pushed lines are never edited. `Hello` and
  `Refused(Version)` are frozen frames. `Refusal` has a `Display` for players. Node certificate: `Config::identity` /
  `--identity`, default `node.pem` in `%LOCALAPPDATA%\CIVBB` or `~/.local/share/civbb`, made once by `secret::kept` (also the
  admin token); `None` = a new one per start (tests). `view --cache` finds packages by `Package::peek_id`, whatever their names.
- `civbb-hub` (#273, ADR 0201; MIT OR Apache-2.0): HTTP API on SQLite, `Hub::open(Config)`, `Hub::serve(listener)`,
  `civbb_hub::invite` (the operator's codes, beside a running hub). `server.rs`: own hyper accept loop (1,024 connections, 5 min each,
  slow heads). `api.rs`: the `routes()` table, `guard` around everything (address rate, `patience` 10 s), extractors `Body<T>` and `Me`
  (session). `credentials.rs`: `Challenges` (stateless until used), signed texts, hashes. `rates.rs`: `Limit` buckets in memory, `client`
  (trusted proxies). `db.rs`: all SQL, `STEPS` (never edit one that ran), one row per pair in `friendships`;
  `accounts.age_status` unused (D6). `Me` holds account and device. `error.rs`: every refusal's status and code. A new route goes into `routes()` and
  `openapi.json`. Tests: `tests/api.rs`; `tests/client/mod.rs` checks answers against the description. `BODY` (4 KiB), `patience` and
  `server::AGE` apply to every route but packages'. Clients sign the host they connect to.
- Instances of a hub (#274, ADR 0204): `protocol::token` (`Claims::sign`, `Token::verify`, `LIFE` 60 s), `protocol::hex`;
  `ClientControl::Enter`, `Refusal::Token`. Node: `Config::hub` / `hub_key`; `door.rs` (`Door::admit`: signature, node, run, expiry on
  `Clock`, once), `Manager::admit`; the account goes to `instance::Player` and `PlayerInfo`; `PUT /instances/{id}` (`admin::Host` to
  `Ready { run, clock }`). Hub: `nodes.rs` (admin client, 3 s; `Place::token`), `keys.rs` (`join.key`), `db/instances.rs`,
  `api/instances.rs`; `[[nodes]]` in `hub.toml`; `civbb-hub key`. `POST /v1/instances/{id}/tokens` opens the instance on the node if
  needed and answers token, address, certificate. Client: `net::Place`, `net::ticket`, `view --ticket`; once the token is
  used (`Far::spent`) the link comes back by its key, and ends with `Refused(Token)` when the seat is gone. `Link::renewing(connect, renew)` then asks `renew` (`ticket::renewal`: `Hub::enter`) for a
  new token on the network thread, with the same key, up to `RENEWALS` (3) in a row, and ends with the hub's refusal if that does not pass
  (`Denied`; ADR 0229). `view --ticket` does not renew. Tests: `node/tests/tokens.rs`, `client/tests/hub.rs` (uses the hub's test client by
  `#[path]`). By hand: the client's start screen, or `crates/hub/examples/visit.rs` for ticket files.
- The client's end of accounts, friends and instances (#305): `civbb-hub-client` `friends.rs` (`register`, `account`, `friends`, `ask_friend`,
  `accept_friend`, `remove_friend`) and `instances.rs` (`open_instance`, `instances`, `link`, `enter`, `ticket`, `close_instance`; `Link` is the
  text people pass on), for owners `lock`, `kick`, `ban`, `unban`, `banned`; `leave`, `invite`, `sign_out`. Ids are the protocol's types,
  checked while reading; `lib.rs` bounds texts (`plain`), lists (`few`) and waits. Tests: `hub/tests/library.rs`,
  `hub-client/tests/lies.rs` (a lying hub).
- Devices and the end of an account (#277, ADR 0215): `db/devices.rs`, `api/devices.rs`. A device without an account posts name, key and
  signature to `/v1/device-codes` and shows the code (row in `device_requests`); a signed-in one of that account posts it to `/v1/devices`;
  the new one polls sign-in. `civbb-hub recover` does the same for the operator and removes the other devices. `Db::delete_account` moves
  the instances to the table `closing`, keeps the name in `freed_names` for 90 days; `tidy.rs` (`Hub::keep_tidy`, every `Config::tidy`, or at
  once by `Hub::forgotten`) has the nodes close what is in `closing`. A row for an account that is gone fails its foreign key, which
  `Error::from` turns into `session`. `civbb-hub-client` has all calls. Tests: `hub/tests/devices.rs`; `hub/tests/node.rs` is a stand-in
  for a node's admin API that can be `away`.
- Removing accounts (#295, ADR 0223): node `Manager::remove(account, Some(instance) | None)` (admin: `DELETE /instances/{id}/players/{account}`,
  `DELETE /players/{account}`): `removed.rs` keeps for 60 s that tokens from before count no more (checked in `instance::run` at
  `Event::Join`), `Event::Remove` ends player, seat and connection with `Refused(Token)`. A node knows no devices, so the account's others are out
  too, until they have a new token. Hub: table `removals`, written with a removed device, `recover` and a deleted account
  (`remove_from_nodes`), worked off by `tidy.rs`, which closes what is in `closing` before it removes; `api::instances::token` checks the device again after the node's clock. A row of `removals` with an instance is for that
  one only. A block by an instance's owner writes such rows too. Tests: `node/tests/tokens.rs`, `hub/tests/removal.rs` (a real node, by the dev-dependency `civbb-node`).
- Who may join (#191, ADR 0226): `instances.type` (`db::Kind`, `invite_only` by default) and `locked`, table `bans` (`until` NULL: for good; a
  kick: `KICK` 5 min). `db/instances.rs`: `SEEN` (own, guest, type), `Db::instance` adds `kept_out`, `Db::admitted` the lock; tokens go by
  `joining` and once more by `admitted`; what only the owner may goes by `owned`, the rest by `ruled`. `db/bans.rs`, `api/bans.rs`: `PATCH /v1/instances/{id}`,
  `DELETE …/players/{account}`, `GET|PUT|DELETE …/bans[/{account}]`. The node only removes. Missing: content limits, groups. Tests: `hub/tests/owners.rs`.
- Muting for everybody (#313, ADR 0233): tables `mutes` and `instances.mutes_changed`/`mutes_told`, `db/mutes.rs`, `api/mutes.rs`: `GET …/mutes`,
  `PUT|DELETE …/mutes/{account}`; library: `mute`, `unmute`, `muted`. `Node::open` sends the whole list with its count of changes in
  `PUT /instances/{id}` (`admin::Muted`), with each token and from `tidy.rs` (`tell_mutes`) until confirmed. Node: `Event::Mute`,
  `Player::muted`, checked first at `Event::Voice` (`Reason::Muted`). `ServerControl::Muted` after `Joined` and at a change; client:
  `Network::muted`, `Voice::silence` (an open microphone stays off afterwards), `Overlay::silenced` (red icon), the voice page's name. Tests:
  `node/tests/muted.rs`, `hub/tests/mutes.rs`, `client/tests/hub.rs`, `client/tests/microphone.rs`.
- Blocks on the hub (#325, ADR 0245): tables `blocks`, `untold_blocks`, `accounts.blocks_changed`; `db/blocks.rs`, `api/blocks.rs`: `GET
  /v1/blocks`, `PUT|DELETE /v1/blocks/{id}`; library: `block`, `unblock`, `blocked`. `Db::block` ends friendship, moderator's right and guest
  rows; `SEEN` hides each one's instances from the other (links: `Db::enter`); `Db::ask` answers `not_found` to the blocked one, `blocked` to
  the blocker. `Node::block` (`PUT /accounts/{account}/blocks`, whole list with its count) is sent before `Node::open` with each token of
  an account that ever blocked, and from `tidy.rs` (`tell_blocks`) to every node with instances until confirmed. Tests: `db/blocks.rs`,
  `hub/tests/blocks.rs` (the stub node).
- Names of the players in an instance (#322, ADR 0242): `api/names.rs`, `POST /v1/instances/{id}/names` (1 to 100 ids, whoever may join, inside
  or not), `Db::names`; library: `names`. Client `net/names.rs`: the `Names` resource (`view::Config::names`, `Runtime::add_names`) asks on a thread
  for the ids `Network::players` brings, once each, and rests 30 s after a failure; the voice page shows the name in place of "Player <number>".
  Tests: `hub/tests/names.rs`, `client/tests/start/names.rs`, `client/tests/voice_controls.rs`.
- Moderators (#312, ADR 0231): table `moderators` (20 an instance, friends of its owner), `db/moderators.rs`, `api/moderators.rs`:
  `GET …/moderators`, `PUT|DELETE …/moderators/{account}`; `GET …/players` (ADR 0249, `Db::inside`; library: `inside`): everybody inside, by
  `Whereabouts::inside`, but who is kept out; test: `hub/tests/players.rs`. Library: `moderators`, `name_moderator`, `remove_moderator`, `Instance::role`. In
  `db/instances.rs` `ruled` (owner, or moderator not kicked) is the check for what both may, `ruled_over` the one for what they do to an account
  (`Error::Protected`: the owner, other moderators). They come in whatever the type or lock. `Db::remove` (friendship) and a ban by the owner
  delete the row, and so does a block. Tests: `db/moderators.rs`, `hub/tests/moderators.rs`.
- Who is online (#311, ADR 0228): `GET /v1/friends` has `presence` and, if the viewer may join it, `instance` (`db/presence.rs`,
  `Db::friends`; library: `Presence`). `whereabouts.rs`, in memory: `heard` what `tidy.rs` got from `Node::inside` (`accounts` in the node's
  `GET /instances`), `coming` for each token given, `removed`; `inside` is the lookup by instance (ADR 0249). `accounts.hidden` (`PATCH /v1/account`; `Hub::hide`): looked up as nobody, so
  like an offline friend in everything. A block ends the friendship, and with it presence. Tests: `hub/tests/presence.rs` (a real node; the stub's
  `who`).
- Empty instances (#279, ADR 0216): each round of `tidy.rs` asks every node for `GET /instances` (`Node::inside`); `Db::close_empty` keeps
  `instances.empty_since` and forgets what was empty for `Config::empty` (15 min); no answer clears it (`Db::unwatched`), and so does a join
  token (`Db::joining`). `Db::forget_instance` is the only way an instance goes: into `closing`. Tests: `hub/tests/tidy.rs`,
  `client/tests/hub.rs`.
- Packages on the hub (#275, ADR 0210): `api/packages.rs` (upload: length, seat, room, `Store::receive`, `check::run`, `Upload::sign`,
  `Db::add_package`), `packages.rs` (files, `Sending` body, `transfer` time for a size, `PackageConfig` = `[packages]` in `hub.toml`),
  `db/packages.rs`. `packages.format` is the file's format version (NULL: not looked at yet; the start reads them with
  `Package::peek_version`, 0 if it can't); other than `FORMAT_VERSION` is `outdated` in the API, CLI and start screen and takes no
  room (ADR 0269). `check.rs`: `run` starts `Config::checker` (the binary itself; tests: `CARGO_BIN_EXE_civbb-hub`) as `civbb-hub check
  <memory> <seconds> <bytes>`, `answer` is its life, `limit` its job object, or its rlimits and on Linux `confine`, a list of allowed system calls (ADR 0275; to run its tests from
  Windows: `scratch/290`, a crate around `check.rs` for musl, in WSL). `civbb-hub.service` confines the hub. `server::Peer::stay` lengthens a connection,
  `rates::Seats` counts what an account does at once. To see why a package fails: `civbb-hub check 1610612736 60 <size> < file`.
  `civbb-format`: `Package::decode_unsigned`, `Package::sign_head`, `CostProfile::count`; manifests have one encoding
  (`PackageError::NotCanonical`). `civbb-hub-client`: `Hub` (sign-in when needed, `packages`, `upload`, `remove`, `download`,
  `package_key`; blocking `ureq`, plain HTTP only to loopback), `device_key` (hex file, as `visit` writes it), `Error::again`,
  `Hub::address`. `civbb upload|uploads|remove --hub <url> --account <key file>`; `view --cache <dir> --hub <url> --account <key file>` finds
  others' avatars through `net::fetch::loader` (cache, else the hub, on 4 threads of its own; checked, shown, then kept). What is kept
  (ADR 0221): `cache.rs` (the unpacked textures use it too, with as much space again), `<cache>/from-hub/<id>.<FORMAT_VERSION>.fetched`,
  up to `--cache-limit <GiB>` (default 10); older formats go first, then the least recently seen (the file's modification time, which `InUse` sets), never one that a client holds
  (`Package::kept`, a shared file lock) and never another file. Tests:
  `hub/tests/packages.rs`, `hub/tests/fetch.rs` (with the real client library, a dev-dependency). `civbb-texture`: the texture decoders of client and hub; `civbb_client::view` re-exports them.

## Release

- `cargo xtask pack` (`tools/xtask/src/pack.rs`, texts and scripts in `tools/xtask/pack/`, ADR 0181) writes
  `target/pack/civbb-<commit>.zip`: client, node, `civbb`, OpenXR loader (built from the sources in `openxr-sys`), `host.cmd`,
  `join.cmd`, guide, licences, and in `shared/items` the example items, signed with a key made for this zip and deleted (ADR 0219). Built in `target/pack-build` with a static C runtime and remapped paths; `notices.rs` collects licence texts and
  fails on a crate without one. `CIVBB_OPTIONS` and `CIVBB_NODE_OPTIONS` add arguments to `join.cmd` and `host.cmd`. Push before
  handing it out: it names the commit as the node's source. Nightly on GitHub: `release.yml` (also the `profile` feature).
- The node's image (ADR 0277, guide `docs/host-a-server.md`): `tools/docker/` (Dockerfile with `.dockerignore` at the root,
  `entrypoint.sh`, `compose.yml`, the Pelican egg, `try.sh`), built, run as compose and as Wings do, joined and pushed to
  `ghcr.io/yannikwirbs/civbb-node` by `.github/workflows/image.yml` (no Docker on the dev PC). Tags: commit, `wire-<version>`
  (named by compose and egg; `tests/container.rs` fails when `VERSION` moves on) and `latest`. `cargo xtask notices <dir>`
  writes its licences folder. The egg has not been imported into a panel yet.

## Script compiler (tools/script-compiler)

- C# scripts of an UdonSharp world plus `world.json` (instances, inspector values) to one Wasm module; .NET `net6.0`, Roslyn (ADR 0279). README there: use, layers, `world.json`.
- Tests: `dotnet test tools/script-compiler/tests` (15 s; not in `cargo xtask ci`, workflow `script-compiler.yml`). A new `tests/scripts/X.cs` is run by .NET and in Wasmtime and compared; `Refused.txt` holds every refused construct with its place.
- Supported: `Start`, `Update`, all integer types, float, bool, char, string, enums, structs, 1-D arrays, for/while/do, `ref`/`out`, `foreach` over arrays and strings, `switch` statements and expressions with constant, type, declaration, relational and `and`/`or`/`not` patterns, `?.`/`??`/`??=` on references (ADR 0286), calls between scripts, properties, inheritance with virtual calls, `is`/`as`/casts between scripts, `[FieldChangeCallback]`, `GetComponent` of scripts, of `Transform` and of the engine's components (ADR 0291: renderers, mesh filter, colliders, rigidbody, audio source, reflection probe, `UI.Text`, `VRC_Pickup`/`VRCPickup` of ADR 0303) with the properties of that ADR's table, `GetComponent(typeof(T))` (of a script class only cast to it at once), `string.Equals` and the usual string functions, by code unit, with or without `StringComparison` (the ones ignoring case and `ToLower` by the lower cases below U+0590; `ToUpper` refused; ADRs 0302, 0308; `library/runtime/StringMembers.cs`), `float.IsNaN`/`IsInfinity`, `Array.Copy`, `ConstrainedCopy` and `CopyTo` between arrays of one type, `Array.IndexOf<T>` of strings and of elements that are one i32 (bool, char, integers to 32 bits, enums, scripts, engine objects, players), `Convert.ToBase64String`/`FromBase64String` (`library/runtime/Base64.cs`), blend shapes, probe rendering, sounds, material values by name or id, assets (`{"asset": n}`) and the `wants` export, static fields and static classes, `object` with boxing, type tests and its text (ADR 0287; exact types), text (ADR 0282: floats as Unity's Mono prints them, constant format strings, interpolation, `string.Format`, enum names, `ToString()` of structs; invariant culture), and of `UnityEngine` what `library/` declares; `Start`/`FixedUpdate`/`Update`/`LateUpdate`/`PostLateUpdate` only on active objects (`FixedUpdate` once a frame, before the delayed events; `OnDestroy` allowed and never called; ADR 0308), `OnEnable`/`OnDisable` as that changes, in `DefaultExecutionOrder` (ADRs 0280, 0301), `Interact` and the four pickup events, `SendCustomEvent` (ADR 0290), `SendCustomEventDelayedSeconds`/`Frames` (ADR 0300: `library/runtime/Later.cs`, run by `update` before the `Update`s, at most 4,096 waiting), attributes only the editor reads (`library/extern/Attributes.cs`). Everything else (interfaces, property and list patterns, `goto case`, `foreach` over a `Transform`, other events) is an error with a place.
- Casts, `as` and `is` between engine types are checked by the handle (#350: bit 30 and `asset_kind` for assets, `component` for the engine's components): a bad cast logs `invalid cast`. GameObject, Transform and Component of one object share a number, so to them only "an object of the scene" is told; a `Texture` passes as `Texture2D`. Still refused: a way down to `Shader`, `is`/`as` of an engine object inside an `object`, players, engine type to script. A cast down between arrays is an error (ADR 0308), as is an array of scripts as one of engine objects (but for a new one without elements).
- Synced fields and network events (ADRs 0295, 0297; `src/Sync.cs`, `library/runtime/Sync.cs`): `[UdonSynced]` on the types ADR 0297 lists (`UdonSyncMode` smoothing ignored), `RequestSerialization`, `SendCustomNetworkEvent`, `[NetworkCallable]`, `OnPreSerialization`/`OnDeserialization`/`OnOwnershipTransferred`; exports `scripts`/`object_of`/`sync`/`save`/`load`/`receive`/`owned`, only in modules that sync, send or have `OnOwnershipTransferred`. A loaded array always counts as changed for its `FieldChangeCallback`. `VRCUrl` is an unknown type. The client doesn't connect it with the network yet (#346).
- Players and owners (ADR 0295, `library/extern/Players.cs`): `Networking`, `VRCPlayerApi`, `Utilities.IsValid` (player, object or script), `VRC_Pickup.PickupHand`, `HumanBodyBones`; `OnPlayerJoined`/`OnPlayerLeft` through the export `player_event`. A player is its number in the module (`Types.IsHandle`), never an inspector value, and has no text. A member of a null player goes on with player 0 where .NET throws. `TeleportTo`, tags and the rest of `VRC_Pickup` (ADR 0303's "not built", `enabled` too) are not declared.
- Its imports are checked against `crates/script-host/api.txt`; the module of `tests/scripts/Spinner.cs` runs in the host's tests too. The Unity exporter starts it for a scene's scripts, with `--reach` (ADR 0292).
- `sh tools/script-lacks.sh [project] [causes]` (5 s): what it lacks for the projects in `corpus/local/udonsharp` (or `$UDONSHARP`), by cause.

## Test data

- Test avatars: `civbb-corpus` (`lean()`, `bloated()`, `generate`, `gltf::to_glb`), and locally `corpus/local/khronos/` (23 Khronos samples), `corpus/local/khronos-quantized/` (4 `KHR_mesh_quantization` samples with their originals, #45) `corpus/local/vrm/` (AliciaSolid 0.x, Seed-san and the twist sample 1.0) and `corpus/local/glb/` (Booth FBX conversions: HAOLAN, Taro, Tessakuchan, Yumeka, Little Blackbird, Ostgaroa, Cokoro), `corpus/local/unity-glb/` (13 exporter outputs, listed with their prefabs in its `exports.txt`) and `corpus/local/unity-truth/` (Unity recordings); see `corpus/README.md`. `civbb inspect <file>` prints what an avatar contains.
