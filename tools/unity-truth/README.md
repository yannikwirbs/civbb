# unity-truth

A minimal Unity project that records Unity's behaviour as JSON test data (ADR 0013). Not a crate.

- `Assets/Editor/Muscles.cs`: humanoid muscle space (ADR 0014). Writes `muscles.json` (table and clip property
  names) and three skeleton recordings (`tpose`, `rolled`, `twist`) to the directory given by `-civbbOut`.
- `Assets/Editor/Mirror.cs`: humanoid mirroring (#89, ADR 0060) on the generated skeleton of `Muscles.cs`: one clip
  played plain, by a mirrored state, a mirrored blend tree child and both. Run
  `tools/unity-batch.sh tools/unity-truth Mirror.Record -civbbOut <abs path>/crates/anim/tests/unity/mirror.json`.
- `Assets/Editor/Constraints.cs`: transform constraints (ADR 0018). Writes `constraints.json`: per case the input
  hierarchy, the constraints in `civbb-format`'s serde shape and Unity's result. Constraints only run in play mode,
  so run it **without** `-quit` (it exits by itself) and give `-civbbOut` as an absolute path (Unity resolves
  relative ones against the project).
- `Assets/Editor/Exported.cs`: an exported avatar's ground truth (#36, ADR 0042): named clips sampled on the prefab
  and its Unity constraints' results under random source poses. The avatars are third-party, so copy the file into
  an exporter host project's `Assets/Editor` and write to `corpus/local/unity-truth/<name>.json`, next to
  `corpus/local/unity-glb/<name>.glb`; `crates/pipeline/tests/unity_export.rs` compares them. Run like
  `Constraints.Record` (play mode, no `-quit`): `-executeMethod Exported.Record -civbbAvatar Assets/<prefab>
  -civbbClips "<clip>;<clip>" -civbbOut <abs path>.json`.
- `Assets/Editor/VrcConstraints.cs`: the VRChat SDK's constraint runtime (#75, ADR 0046): generated cases with
  Solve In Local Space, Freeze To World and Rebake Offsets When Unfrozen, ten frames each. It needs the SDK, so
  copy it into `corpus/local/unity-export-vrc/Assets/Editor` and run it there; it reaches the SDK only by reflection
  and the cases hold no third-party data, so the output is committed:
  `tools/unity-batch.sh corpus/local/unity-export-vrc VrcConstraints.Record -civbbOut <abs path>/crates/anim/tests/unity/vrc_constraints.json`.
- `Assets/Editor/VrcContacts.cs`: the VRChat SDK's contact runtime (#75, ADR 0047): a sender moving through a
  receiver, one step a frame, for sphere, capsule and box shapes, the receiver types and face proximity. Run it like
  `VrcConstraints.cs`, with `-civbbOut <abs path>/crates/dynamics/tests/unity/vrc_contacts.json`.
- `Assets/Editor/BodyPose.cs`: Unity's humanoid body pose (#52) on `Muscles.cs`'s generated skeletons (plain, rolled
  axes, and plain without upper chest, and without upper chest and toes, the bones left unmapped):
  `HumanPoseHandler` poses with muscles, body position and rotation set, every node's world placement and
  `GetHumanPose` of the result. Runs in this project:
  `tools/unity-batch.sh tools/unity-truth BodyPose.Record -civbbOut <abs path>/crates/anim/tests/unity/body_pose.json`;
  `crates/anim/tests/body_pose.rs` replays it.
- `Assets/Editor/Scales.cs` (with `Scales.shader`): how Unity draws rigid and skinned meshes below mirrored and unevenly
  scaled transforms (#253, ADR 0189): world matrix, the normal and tangent a shader gets, the side drawn. It renders:
  `tools/unity-batch.sh --graphics tools/unity-truth Scales.Record -civbbOut <abs path>/crates/pipeline/tests/unity/scales.json`;
  `crates/pipeline/tests/scale.rs` replays it.
- `Assets/Editor/Emission.cs` (with `Emission.shader`): the colour a shader gets while clips animate some components of
  `_EmissionColor`, and the Standard shader's emission with and without its keyword (#281). It renders:
  `tools/unity-batch.sh --graphics tools/unity-truth Emission.Record -civbbOut <abs path>/crates/pipeline/tests/unity/emission.json`;
  `crates/pipeline/tests/emission.rs` replays it.
- `Assets/Editor/ExporterCase.cs`: exports a generated avatar with `tools/unity-exporter` (a package of this project) and
  records what Unity shows of it (#256, ADR 0198): `tools/unity-batch.sh tools/unity-truth ExporterCase.Record -civbbOut
  <abs path>/crates/pipeline/tests/unity`; `crates/pipeline/tests/exporter.rs` compares them. Run it after exporter changes.
- `Assets/Editor/StandInCase.cs`: exports a generated `.unitypackage` with VRChat components, written as text, through the
  exporter's stand-ins (#217, ADRs 0258 and 0259), and a humanoid whose standard colliders are sized: `tools/unity-batch.sh tools/unity-truth StandInCase.Record -civbbOut
  <abs path>/crates/pipeline/tests/unity`; `crates/pipeline/tests/standin.rs` checks each part. Run it after exporter changes.
- `Assets/Editor/Machines.cs`: which state each layer is in after every update, for controllers written as text (#278, ADR 0211;
  the format is at its top): `tools/unity-batch.sh tools/unity-truth Machines.Record -civbbCases <abs path>/<name>.txt -civbbOut
  <abs path>/<name>` writes `<name>.glb` and `<name>.json`; `crates/pipeline/tests/machines.rs` replays `transitions` and
  `machines`, and others with `CIVBB_MACHINES`. At most 512 layers a file. It may end with an error after both files are written.
- `Assets/Editor/Goldens.cs`: the animator golden cases (#54, ADR 0065): builds each `crates/anim/tests/golden/*.json`
  controller with the AnimatorController API, plays its frames (parameters set, then one evaluation of `dt`) and
  records every expected value and current state. Nodes with `materials` get a renderer (`Unlit/Color` or `Standard`);
  `<node>:<material>:<property>` keys read what that material's shader receives (the renderer's property block, else
  the material), ADR 0067. Layers with a `group` go into a controller of their own, stacked by a layer mixer. A `mask` may name parts of the human body
  as `~LeftArm`, and a layer may have no states (#264). A new case may
  hold any expected values at first: record, copy the recorded ones in, and say in `source` what they show.
  `tools/unity-batch.sh tools/unity-truth Goldens.Record -civbbCases <abs path>/crates/anim/tests/golden -civbbOut <abs path>/crates/anim/tests/unity/goldens.json`;
  `crates/anim/tests/golden.rs` checks the cases' expectations against it. It needs no SDK, so it also runs in the SDK
  host project (2022.3) unchanged.
- `Assets/Editor/MuscleFrames.cs`: the muscle frames Unity's `AvatarBuilder` derives (#53, ADR 0064) on the generated
  humanoid reshaped one way at a time (rolled axes, sloped shoulders, A-pose, arms forward, bent elbows, curved spine,
  legs apart, bent hands, curled fingers, turned feet, tilted hips, turned head; thumb roots moved, thumbs turned and
  twisted, fingers fanned and moved, hand rolled, #95): each mapped bone's pre, post and
  limit sign. `tools/unity-batch.sh tools/unity-truth MuscleFrames.Record -civbbOut <abs path>/crates/anim/tests/unity/muscle_frames.json`;
  `crates/anim/tests/muscle_frames.rs` replays it.
- `Assets/Editor/BuildSkeleton.cs`: the skeleton each export's `Avatar` was built from (`humanDescription.skeleton`,
  #95, ADR 0072), which Unity's muscle frames follow and whose thumbs and fingers often differ from the prefab's rest.
  Third-party data: copy it into the exporter host project and write to `corpus/local/unity-truth`:
  `tools/unity-batch.sh corpus/local/unity-export-vrc BuildSkeleton.Record -civbbList <abs path>/corpus/local/unity-glb/exports.txt -civbbOut <abs path>/corpus/local/unity-truth`;
  `crates/pipeline/tests/unity_export.rs` derives frames from it.
- `Assets/Editor/RootMotion.cs`: a humanoid clip's root-motion settings (#52, ADR 0063): one clip whose body pose moves
  and turns, played with `applyRootMotion` off under every combination of the bake, keep-original, feet and loop-pose
  flags, with and without orientation and level offsets, plus non-looping and cycle-offset cases; per sample the hips
  and `GetHumanPose`'s body pose. `tools/unity-batch.sh tools/unity-truth RootMotion.Record -civbbOut <abs path>/crates/anim/tests/unity/root_motion.json`;
  `crates/anim/tests/root_motion.rs` replays it.
- `Assets/Editor/VrcPhysBones.cs`: the VRChat SDK's PhysBone runtime (#75, ADR 0049): a four-bone chain on a root
  moving along a scripted path (still, sway, turn, lift) for 1.5 s, versions 1.0 and 1.1, both integration types,
  one parameter at a time and sweeps (pull, spring, momentum, stiffness, gravity, falloff, immobile, limits,
  endpoint, colliders including inside capsules thinner and fatter than the bone, scale, scaled bones against unscaled
  colliders); `bone_scales` holds B0 to B4's local scales. Cases are built in play
  mode on the first tick, so their first step already runs at the pinned frame time. Run it like `VrcConstraints.cs`, once per frame time:
  `-civbbOut <abs path>/crates/dynamics/tests/unity/vrc_physbones.json` (60 Hz, every case), then with
  `-civbbDt 0.0111111114` into `vrc_physbones_90hz.json` and `-civbbDt 0.0333333351` into `vrc_physbones_30hz.json`
  (the cases in `RateCases`); `crates/dynamics/tests/vrc_physbone.rs` replays all three.

`unity run` picks the editor pinned in `ProjectSettings/ProjectVersion.txt`. It always adds `-quit`, so
`Constraints.Record` needs the Editor binary itself:

```
unity run tools/unity-truth --no-tail --log-file <log> -- -executeMethod Muscles.Record -civbbOut <abs path>/crates/anim/tests/unity
"$(unity editors path 6000.3.28f1 --format human)/Editor/Unity.exe" -batchmode -nographics -projectPath tools/unity-truth   -executeMethod Constraints.Record -logFile <log> -civbbOut <abs path>/crates/anim/tests/unity
```

The first run imports the project (under a minute). The log ends with `CIVBB muscles recorded to ...`; Unity
licensing and network warnings in the log are harmless offline.
