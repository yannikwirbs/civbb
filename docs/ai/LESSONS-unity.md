# Lessons: Unity

Read before working on the Unity Editor, the exporter (`tools/unity-exporter`) or ground truth (`tools/unity-truth`). Add a line whenever something costs more than one attempt.

- Unity animator semantics: the manual's Transitions page and `AnimatorStateTransition.exitTime` reference are the authoritative sources (any-state first, ordered interruption, exit time); Write Defaults is only documented by the community (VRC School, VRCFury `technical/wd`). Johansen's thesis PDF (runevision.com/thesis) gives the 2D blend formulas; extract it with `pdftotext` (in Git Bash).
- Unity is installed outside the default paths: Editors under `G:/Unity/editor/<version>/` (they move when the owner updates: `G:/Unity6` was gone on 2026-11-06). Ask the CLI: `unity editors --format tsv` lists versions and paths, `unity editors path <version> --format human` prints one (piped without `--format`, CLI 1.0.1 prints a key/value table). The Unity CLI (`C:/Users/xxsay/AppData/Local/Unity/bin/unity.exe`) is on the user PATH but not in sessions started before it was installed: call it by full path. Licence check: `unity license status --json`. Don't conclude "not installed" from `C:/Program Files` alone.
- Unity batch runs take about 20 s: `unity run <project> --no-tail --log-file <log> -- -executeMethod Class.Method <own args>` (Editor from `ProjectVersion.txt`; upgrade a project with `unity run <project> --editor-version <new>`). `unity run` always adds `-quit`, so a method that needs play mode (`Constraints.Record`) quits before it runs and still exits 0: call `"$(unity editors path <v> --format human)/Editor/Unity.exe" -batchmode -nographics -projectPath ...` without `-quit` for those. `unity run` resolves relative paths against the project: pass absolute ones; read own args with `Environment.GetCommandLineArgs()`. Licensing and `config.uca.cloud.unity3d.com` errors in the log are harmless. `Avatar` internals (`GetPreRotation`, `GetPostRotation`, `GetLimitSign`, `GetZYRoll`) are reachable by reflection; `AnimationUtility.GetAnimatableBindings` lists a humanoid's clip property names.
- Unity constraints only evaluate in play mode. Batch mode can enter it: set `EditorSettings.enterPlayModeOptions` to disable domain and scene reload, `EditorApplication.EnterPlaymode()`, tick in `EditorApplication.update`, exit with `EditorApplication.Exit(0)` (no `-quit`). Pass output dirs as absolute paths (relative ones resolve against the project), and wrap the work in try/finally around `Exit`: an exception in an update callback leaves the editor running until the timeout.
- Hub says "Activation of your license failed": look for 408 in `%LOCALAPPDATA%/Unity/Unity.Licensing.Client.log`. On
  2026-12-22 Unity's licence server hung past the client's 15 s limit; a retry worked once an empty
  `POST https://license.unity3d.com/licenses/v1/context` answered 401 within a second or so.
- Unity batch runs exiting 198 with "No valid Unity Editor license found" mean the licence lapsed, not a project
  problem: check `unity license status --format json` (`LICENSE_NOT_ACTIVE`) before debugging. Reactivating needs
  `--accept-eula`, which is the owner's call. C# still compiles without a licence: Unity's bundled Roslyn
  (`Editor/Data/DotNetSdkRoslyn/csc.dll` run by `Editor/Data/NetCoreRuntime/dotnet.exe`) against
  `Editor/Data/Managed/UnityEngine/*.dll` and `NetStandard/ref/2.1.0/netstandard.dll`.
- Unity YAML assets may start with a UTF-8 BOM before `%YAML` (44 of HAOLAN Quest's); classify by
  `removeprefix(BOM)`, or they look binary-serialised.
- `AssetDatabase.ImportPackage` is asynchronous: a batch method that calls it and exits (or any `unity run`, which
  adds `-quit`) imports nothing, though its own log line says it did. Exit from `importPackageCompleted`/`Failed`
  and run the Editor binary without `-quit`; check `Assets/` afterwards, not the log.
- VRChat avatars' root `Animator` has no controller: the playable-layer controllers hang off the avatar descriptor,
  a missing script without the VRChat SDK. Find controllers with `AssetDatabase.FindAssets("t:AnimatorController")`.
- Scratch editor scripts for probing (`corpus/local/unity-export/Assets/Editor/Probe.cs`) are fine: the host project
  is gitignored; they never go into `tools/unity-exporter`.
- In the VRChat SDK host project, `AssetDatabase.ImportPackage` is followed by a domain reload (the SDK changes
  settings and recompiles), which drops static callbacks: the Editor then idles until its timeout. `Batch.Import`
  polls for the package's assets and resumes from `SessionState` (ADR 0042).
- Unity batch recordings of a prefab: animators with `CullUpdateTransforms` (most VRChat avatars) evaluate nothing
  without a camera, so a sampled clip silently equals the rest pose. Set `cullingMode = AlwaysAnimate`.
- `Object.Instantiate` resets Unity constraints' at-rest values (position, rotation, scale, parent, aim; not look-at)
  to the target's local transform; `LoadPrefabContents` and `PrefabUtility.InstantiatePrefab` keep the serialized
  ones. A runtime loads avatars by instantiating, so the exporter writes the local transform (ADR 0042).
- Read VRChat enums from `SerializedProperty.enumNames[enumValueIndex]`: their underlying values are not
  sequential (menu control types are 101 to 203).
- A material whose shader is missing shows `Hidden/InternalErrorShader` but keeps its saved properties, and its
  `.mat` file still names the shader GUID (`m_Shader: {fileID, guid}`); lilToon's variant GUIDs are in its
  `.shader.meta` files on GitHub (ADR 0043). Saved properties include leftovers of earlier shaders: fingerprint by
  GUID or name before marker properties.
- Grepping Unity logs for `CIVBB` matches every path under the repo; grep `CIVBB (exported|failed|imported)`.
- **Record nothing new from the VRChat SDK's runtime** (ADR 0155); the notes on it below are for reading the existing tests.
- The VRChat SDK's runtime components are drivable by reflection without an SDK reference: VRChat constraints have
  public fields (`FreezeToWorld`, `IsActive`, `GlobalWeight`, ...; sources via `GetSource`/`SetSource`) and need
  `ApplyConfigurationChanges()` after edits; contact receivers expose their value as the public `paramValue`. Dump a
  type's API with a reflection probe (`ApiProbe.cs` pattern) before guessing names. The SDK registers contacts during
  the first play-mode frame: compare from the second.
- `Time.captureDeltaTime = 1/60f` (set each tick) pins play mode's frame time in batch runs, so recorded velocities
  are exact.
- Recorded paths that land exactly where two shapes touch go either way in the SDK (float noise, worse far from the
  origin): offset paths a fraction of a step from round distances.
- Shader packages carry editor code (lilToon generates shaders with a scripted importer), so `Batch.Import` refuses
  them. A `.unitypackage` is a tar.gz of `<guid>/{asset, asset.meta, pathname}`: unpack it into the project with the
  GUIDs kept (check every `pathname` stays under `Assets/`), or put a VPM zip under `Packages/<name>`. Saved
  materials find their shader by GUID only. `-nographics` logs "Shader Unsupported: All subshaders removed" for
  every shader; harmless, but rendering needs a device (`tools/unity-batch.sh --graphics`).
- Avatar prefab roots sit anywhere in the creator's scene (Tessakuchan at (-1.5, -0.9, -4.2)); the exporter writes
  no root transform, so anything that compares with an export resets the instance root to identity.
- Running VRChat playable layers in Unity without the client: a humanoid places the hips from the clip's body pose
  (RootT/RootQ), the SDK's `proxy_*` clips are real animations (arms down), and a Gesture layer without the
  descriptor's mask overrides the whole body. Log `GetCurrentAnimatorClipInfo` per layer before guessing why a pose
  differs.
- In a linear project, `Camera.backgroundColor`, `Light.color` and `RenderSettings.ambientLight` take gamma-encoded
  colours (pass `linear.gamma`); `RenderSettings.ambientProbe` (`SphericalHarmonicsL2.AddAmbientLight`) is linear.
  An ARGB32 sRGB target read with `ReadPixels` into an sRGB `Texture2D` and `EncodeToPNG` gives our background
  texel exactly.
- Components added in edit mode before `EnterPlaymode` get their first play-mode step at an unpinned frame time:
  build recorded cases on the first play-mode tick (inactive, configure, then `SetActive(true)`), after setting
  `Time.captureDeltaTime`. The SDK's PhysBones take two steps on a chain's first frame.
- GitHub's Windows CI job can sit in rust-cache's post step for many minutes after `cargo xtask ci` succeeded:
  read the step conclusions (`gh api repos/.../actions/jobs/<id>`) before suspecting a hang.
- The exporter used to skip every texture that was not PNG or JPEG without a warning in the output (only a count in
  the log line, "N textures skipped"): check that count after an export; a skipped albedo renders white.
- A humanoid in Unity writes every muscle each frame; muscles no active clip animates read exactly 0 (the muscle-zero
  pose: arms down, hands forward), not the bind pose. `Reference.Render` logs each layer's clips (`->` marks a
  transition's next state) and the rest muscles into the run's log (`CIVBB rest`); `rerender.sh` keeps them in
  `corpus/local/unity-ref/<name>/render.log`. Muscles uniformly scaled against the clip's keys mean a transition.
- `ParentChangeDetector` on a bone marks an SDK PhysBone chain root. The SDK rotates the root itself; edit-mode
  rest equal to the export but a different play-mode rotation means PhysBone motion, not a wrong export.
- The SDK's state behaviours (parameter driver, playable and animator layer control) do nothing in Unity without the
  client: drivers call the static `VRC_AvatarParameterDriver.OnApplySettings`; layer controls call an instance
  `ApplySettings` that their static `Initialize` (from Awake) must set, so hook it before creating the controllers.
  A reference that differs from ours right after a reset or AFK toggle is missing these hooks.
- Animator semantics are cheap to probe in edit mode: an in-memory `AnimatorController` on a bare GameObject (or an
  instantiated humanoid prefab with `HumanPoseHandler`) in a `PlayableGraph`, stepped with `graph.Evaluate(dt)`.
  Give the incoming value a distinct number (a state writing 9 before the tested one): an incoming value equal to
  the clip's makes "hold" and "renormalise" look the same.
- `-executeMethod` needs a zero-argument static method and fails ("has 3 arguments") when the class also has an
  overload of that name: give helpers other names.
- Pinning shader time in a reference render: `Shader.SetGlobalVector("_Time", ...)` before `camera.Render()` is
  overwritten (Unity sets `_Time` per camera); set it from a camera command buffer (`CameraEvent.BeforeForwardOpaque`
  and `BeforeForwardAlpha`). Check the images changed (`cmp`) before reading scores.
- A muscle map (mirroring) shows in one run: give every muscle a distinct value in one clip, play it both ways and
  match outputs by magnitude. Use `Muscles.BuildAvatar`'s generated skeleton: corpus avatars lack eyes, jaw or upper
  chest, and its recordings can be committed.
- The descriptor's standard colliders read cleanly as `SerializedObject` properties `collider_<head|torso|handL|...|
  fingerLittleR>` (`state` Automatic/Custom/Disabled, `transform`, `radius`, `height`, `position`, `rotation`) after
  `UpdateAutoColliders()` and `so.Update()`. The SDK puts feet on mapped toes and fingers on their last mapped bone.
- lilToon Multi hard-wires every `_Use*` toggle to true (`lil_common.hlsl`, `LIL_MULTI`): features follow keywords
  only, so setting `_UseEmission` 0 changes nothing; zero the colour instead. Change instance materials
  (`renderer.materials`) in play-mode probes, never `sharedMaterials` (asset edits persist).
- Probe flags matched with `Contains` overlap ("nograd" contains "grad"): an exception in the update callback is
  logged as `CIVBB failed` while the run still exits 0, and the image looks unchanged. Grep the log for it.
- In-memory humanoid clips: `clip.SetCurve("", typeof(Animator), "RootT.y", ...)` alone does not make a humanoid clip
  (`humanMotion` false, nothing plays); add one muscle curve. The body pose a clip writes depends on its
  `AnimationClipSettings` (bake into pose, keep original, `level`): with `applyRootMotion` off an unbaked clip's yaw
  is dropped. Check a clip's settings before reading its RootT/RootQ as the body pose.
- Fitting a Unity rule over many boolean settings: record the full combination matrix once (`RootMotion.cs`: 2^8
  flag sets x offsets, 30 s), then fit in Python with residuals grouped by flag string: one wrong term shows as
  exactly the groups that share a flag (the level's sign showed as all 64 offset groups). Sample at times where the
  curve's start, end and middle all differ, or terms like "relative to the start" cancel out.
- `GetHumanPose` after a graph evaluation reads the body pose the clip actually applied (relative to the Animator's
  transform), which is the quantity to fit; with root motion discarded it differs from the clip's RootT/RootQ.
- Unity builds a humanoid `Avatar` from `avatar.humanDescription.skeleton`, the pose at import (Enforce T-Pose and
  the like), not the prefab's rest: on the corpus they differ at thumbs (10 to 32 degrees) and fingers. Compare
  anything derived from the skeleton (muscle frames) with Unity on that pose (`BuildSkeleton.cs`, ADR 0072).
- Material probes: an animator writes material curves into the renderer's `MaterialPropertyBlock` (`GetPropertyBlock`
  without an index). In a linear project `GetVector` on it returns the shader-visible linear value and `GetColor` the
  curve's (gamma) value; render to an `ARGBFloat` target (`Camera.Render`, `--graphics`) to see what a shader gets.
- With DNS failing (`Curl error 6: Could not resolve host: cdp.cloud.unity3d.com` in the log) a batch run in the SDK
  host project can idle for minutes before running the method or after writing its output. Check the log for the
  method's lines, then stop only your own run by PID (Win32_Process command line).
- Surveying the corpus for a VRChat component: grepping the SDK DLL or the packages for guessed serialized field
  names (`SourcePath`, `PlaybackOrder`) found nothing because the names were wrong, which proves nothing. Walk the
  real objects instead: a scratch `BehaviourSurvey.cs` (every `AnimatorController` under `Assets/`, behaviours by
  type name, about 60 s) answered it. Give any text scan a positive control (a marker known to be present).
- The VRChat SDK's dynamics are managed code in Unity: no job struct in `VRC.Dynamics.dll` has `[BurstCompile]`
  (`PhysBoneJob`, `VRCConstraintJob`, the contact broadphase), so PhysBones cost 10x+ what Burst would, in the Editor
  and in any player. A `(Burst)` marker name proves nothing (every job registers one); check which marker gets the
  time, or time with `--burst-disable-compilation` (unchanged means no Burst). Burst itself works in batch mode.
- Timing Unity on one core: `JobsUtility.JobWorkerCount = 0` plus `Process.ProcessorAffinity`; then `PlayerLoop`
  (a `ProfilerRecorder`) is all the frame's CPU work. Find where time goes by recording every available
  `TimeNanoseconds` marker once (`Baseline.Measure -civbbTop N`).
- AvatarOptimizer refuses `-nographics` ("MeshInfo2 does not support -nographics"): run with `--graphics`. NDMF's
  `AvatarProcessor.ProcessAvatar` fills the descriptor's default playable layers with copies of the SDK controllers
  and clones the `proxy_*` clips (no package path any more): compare layers and proxies from before processing.
- `Arg(name)` helpers that return the next argument miss a value-less flag passed last: test flags with
  `GetCommandLineArgs().Contains`.

- `Constraints.Record`'s `-civbbOut` is a directory (it writes `constraints.json` into it); given a file path it exits 0 and writes nothing. Check the output file exists after any recorder run.
- Without a valid licence the exporter's C# can still be type-checked: `<Editor>/Data/NetCoreRuntime/dotnet.exe
  <Editor>/Data/DotNetSdkRoslyn/csc.dll` with every DLL of `Data/Managed/UnityEngine` and `Data/NetStandard/ref/2.1.0` as
  `-r:` (a response file; `-nostdlib+ -langversion:9.0`). `unity license status` says whether one is active.
- `AudioClip.GetData` works in batch with `-nographics` after a PCM reimport. Setting the importer's old values and
  saving rewrites an older `.meta` in Unity's current format: write the file's bytes back and `ImportAsset` instead, and
  check with a hash on a real project, not only on files the same Editor made. `OnStateExit` fires when the cross-fade ends, not when it starts.
- "Connectivity with IL Post Processor runner cannot be established yet", repeated for minutes, means the PC is
  overloaded; the run finishes by itself.
- `Goldens.Record` also runs in plain 2022.3: a scratch project with `Goldens.cs`, `Muscles.cs`, a `ProjectVersion.txt` and the animation
  module is enough. It rules out a version difference (#264).
- `unity-batch.sh` can report exit 139 after the output file was written (a crash while quitting): check the file before running again.
- The first Unity run in a fresh worktree took 4 minutes on a busy PC, with the log standing at "Compiling Scripts"; later ones 8 to 70 s (#265).
- The exporter can be tested without the SDK in `tools/unity-truth`. Its assembly is not auto-referenced, so call it by reflection (#256).
- `unity editors path` prints backslashes, which breaks shell globs: pipe it through `tr '\\' '/'`.
- A recorder that needs linear colour can set `PlayerSettings.colorSpace` for its run, but must put it back: the generated `ProjectSettings` are
  shared by the other recorders of that worktree (#281).
- A circle of entry transitions between sub-state machines hangs Unity (#278).
- A batch run can also end with a `StackOverflowException` in `EditorApplication.Exit` after its files were written: check the files (#278).
- A `StateMachineBehaviour` in an `Editor` folder is dropped from controllers (#278).
- Keep `Machines.Record` files to 512 layers and 2,048 state entries (about 340 random cases), or our importer refuses them (#278).
- Type-checking the exporter takes 10 s: `Data` is under `<version>/Editor`, and `-define:UNITY_EDITOR` belongs in the response file (#92).
- Unity's YAML parser refuses an empty list item written as `  -` without the space after it, and loads the part of the file before it without failing:
  write `- ''` and grep the log for `Unable to parse`. Numbers interpolated in C# follow the PC's locale (`0,5`): write them as text in made-up YAML (#217).
- Type-checking the exporter needs the list of DLLs in a response file; on the command line csc fails with "Argument list too long" (#260).
- What a reference render plays shows without the SDK too: `Reference.Render` in a project without it logs each state's clips and muscles. Its
  states run one after another and never reset a parameter: replay them in that order on one instance before comparing (#270).
- References can be rendered without the SDK: `corpus/local/unity-nosdk` (all avatars, exporter, lilToon, Poiyomi, UTS2), `Reference.Render` as in the exporter's
  README. The first import takes 2 minutes, then 6 to 10 s per avatar. Pink there is one of the SDK's own `VRChat/Mobile` shaders (#333).
- In batch mode objects made by a script don't mark a scene dirty: save the scene first, then check that `isDirty` stays false (#343).
- `NewScene(EmptyScene)` still has `RenderSettings.skybox` set, which the world export counts as left out (#343).
- What a .NET program started from Unity prints is read as UTF-8 only if that program sets `Console.OutputEncoding` (#343).
- `tools/unity-truth` is in Gamma colour space, where `graphicsFormat` of a colour texture is not sRGB: ask `Texture.isDataSRGB`. `AssetDatabase.CreateAsset` renames a mesh
  to its file's name (#351).
