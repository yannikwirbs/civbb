# unity-exporter

CIVBB's Unity editor package (`civbb.unity-exporter`, ADRs 0037 and 0038): exports an avatar prefab or a scene as a
world to the source package of design doc §9, glTF plus `X_*` extensions. Not a crate (excluded from the workspace). Editor-only;
links no VRChat SDK code.

- `Editor/ExportWindow.cs`: what the two windows of *Tools > CIVBB* share (ADRs 0261, 0288), UI only; `AvatarWindow.cs`
  and `WorldWindow.cs` say what is exported.
- `Editor/AvatarExport.cs`: the avatar's steps: find it, write a copy of it that stands at the origin, run `civbb build`.
- `Editor/WorldExport.cs`: a scene as a world: its GLB and the settings file of `civbb build --world` (ADR 0288).
- `Editor/ScriptExport.cs`: the scene's UdonSharp scripts: `world.json`, the project's sources and the run of
  `tools/script-compiler` (ADR 0292).
- `Editor/Batch.cs`: batch entry points `Civbb.Exporter.Batch.Import` and `Civbb.Exporter.Batch.Export`.
- `Editor/UnityPackage.cs`: lists a `.unitypackage`'s asset paths so the import step can refuse packages with code.
- `Editor/StandInPackage.cs`: without the VRChat SDK, the import takes a copy of the package whose VRChat components are our
  stand-ins (ADR 0258).
- `Editor/SdkAssets.cs`: the SDK's clips (empty), blend trees (ours) and masks that such a copy gets added (ADR 0259).
- `Editor/StandardCollider.cs`: sizes a standard collider from the skeleton, without the SDK and a stored one (ADR 0259).
- `Runtime/WorldRules.cs`: our component for a world's rules.
- `Runtime/`: else the stand-ins, classes with VRChat's serialized field names and no behaviour, each marked with the name of the
  class it stands for.
- `Editor/Glb.cs`: the GLB writer: nodes, meshes, skins, morph targets, materials with their saved properties as
  `X_toon_material` (ADR 0043), textures, `X_avatar` (humanoid, muscle frames, viewpoint, face).
- `Editor/AnimatorExport.cs`: animator controllers and clips as `X_animator` (ADR 0041; curves per ADR 0039).
- `Editor/BehaviourExport.cs`: VRChat state behaviours as format behaviours (ADR 0042), play audio included (ADR 0162).
- `Editor/AudioExport.cs`: AudioSources and their clips as `X_audio` (ADR 0162). Clips are written as 16-bit WAV; one
  that cannot be read as imported is reimported as PCM for the export, then its `.meta` is put back.
- `Editor/ConstraintExport.cs`: Unity constraint components as `X_constraints`.
- `Editor/VrcExport.cs`: VRChat components (ADR 0042): descriptor (playable layers, viewpoint, visemes, blink, eye
  look, expressions, standard colliders as body-part senders per ADR 0061), PhysBones and colliders, the hands and
  fingers that push PhysBones (ADR 0256), contacts,
  VRChat constraints. Read by field name; no SDK reference.
- `Editor/Json.cs`: JSON text helpers and the X mirror for vectors, rotations and Euler angles.
- `Editor/Reference.cs`: reference renders for parity (ADR 0048): `Civbb.Exporter.Reference.Render` renders a
  prefab with the rig, light and states of a `civbb-client rig` hand-off, one PNG per state and view, in play mode.
- `Editor/Baseline.cs`: Unity CPU baselines (ADR 0081): `Civbb.Exporter.Baseline.Measure` steps 0, 1 and 40 copies
  of a prefab in play mode as our bench steps them, job workers off and the process on one core, optionally after
  AvatarOptimizer through NDMF (`-civbbOptimize`), and writes per-marker milliseconds per frame. Runner:
  `corpus/unity_baseline.py`.

Status: runs without the VRChat SDK on Unity 6000.3.28f1 and 2022.3.22f1, and with it (3.10.6) on 2022.3.22f1. All humanoid
prefabs of the 11 local avatar packages export with the SDK; meshes, triangles, shapes, joints and bind poses match the Blender
conversions in `corpus/local/glb/` (comparison on #36). Without the SDK, VRChat components export too when the package came in
through `Batch.Import` (ADR 0258; compared with the SDK's export on all 13 avatars), and what the SDK itself has:
its `proxy_*` clips and masks are there by name, its three blend trees as ours, and automatic standard colliders are sized
from the skeleton (ADR 0259). Each export logs what it skipped.

## Install

In a creator project's `Packages/manifest.json`:
`"civbb.unity-exporter": "https://github.com/yannikwirbs/civbb.git?path=tools/unity-exporter"`.

## Export an avatar

Open the avatar's project and choose *Tools > CIVBB > Export avatar*. The selected avatar is filled in. Choose the
`civbb` program (in the zip) and an output folder; **Check** lists what would be left out, **Export** writes the
`.civpkg` and shows the compiler's report. The signing key is made on first use as `signing.key` in your local
application data folder `CIVBB` (keep it secret; whoever sees the avatar needs `signing.key.pub`).

## Export a world

Save the scene and choose *Tools > CIVBB > Export world*, then as above. Every object of the scene but `EditorOnly` ones is
in it; players stand on and bump into what is drawn (not colliders) and start around the origin. `VRCStation`s are seats.
Add *CIVBB > World rules* to any object to allow flight or limit eye height. **Check** lists what is left out (lights,
lightmaps, skybox among it).

UdonSharp scripts come along, compiled by our script compiler, which has to lie beside the `civbb` program:
`dotnet publish tools/script-compiler -c Release -o <folder of civbb>/script-compiler`. Without it, or when a script does
not compile (the console has each error with its place), the world is exported without its scripts, and **Check** says so.

## Local runs on the Booth corpus (sessions)

Two gitignored host projects: `corpus/local/unity-export-vrc` (Unity 2022.3.22f1 with the VRChat SDK, created by
the owner with the Creator Companion; use this one) and `corpus/local/unity-export` (Unity 6, no SDK). Both list the
exporter as `"civbb.unity-exporter": "file:../../../../tools/unity-exporter"` in `Packages/manifest.json`. The SDK-less
one was created with:

```
"$(unity editors path 6000.3.28f1 --format human)/Editor/Unity.exe" -batchmode -nographics -quit -createProject D:/Documents/Repos/CIVBB/corpus/local/unity-export -logFile <log>
```

then add `"civbb.unity-exporter": "file:../../../../tools/unity-exporter"` to its `Packages/manifest.json`.
Import a package, list the humanoid prefabs, export one. `AssetDatabase.ImportPackage` is asynchronous and `unity
run` always adds `-quit`, so the import runs through the Editor binary without `-quit` and exits once every asset of
the package exists (ADR 0042; it survives the domain reload the SDK triggers):

```
"$(unity editors path 2022.3.22f1 --format human)/Editor/Unity.exe" -batchmode -nographics -projectPath D:/Documents/Repos/CIVBB/corpus/local/unity-export-vrc -logFile <log> -executeMethod Civbb.Exporter.Batch.Import -civbbPackage <abs path>.unitypackage
unity run corpus/local/unity-export-vrc --no-tail --log-file <log> -- -executeMethod Civbb.Exporter.Batch.Export
unity run corpus/local/unity-export-vrc --no-tail --log-file <log> -- -executeMethod Civbb.Exporter.Batch.Export -civbbAvatar Assets/<prefab> -civbbOut <abs path>.glb [-civbbLayers "Base=Assets/<controller>;Gesture=...;FX=..."]
```

Without `-civbbLayers`, the descriptor's playable layers fill the groups `Base`, `Additive`, `Gesture`, `Action`,
`FX` (ADR 0042). `-civbbLayers` overrides that with controllers named by asset path, in order (projects without the
SDK). The importer adds a group named `Additive` to those before it (ADR 0197); all others replace.

Each exits by itself (0, or 1 with `CIVBB failed:` in the log). Check the result with `civbb inspect <glb>`
next to the Blender conversion in `corpus/local/glb/`.

Re-export all local exports after an exporter change (about 20 s each). `corpus/local/unity-glb/exports.txt`
(gitignored) lists them as `<name>|<prefab asset path>`; the GLB's root node is the prefab's name:

```
while IFS='|' read -r name prefab; do
  unity run corpus/local/unity-export-vrc --no-tail --log-file "<scratch>/exp-$name.log" -- -executeMethod Civbb.Exporter.Batch.Export \
    -civbbAvatar "$prefab" -civbbOut "D:/Documents/Repos/CIVBB/corpus/local/unity-glb/$name.glb" > /dev/null 2>&1
  echo "$name $(grep -aE 'CIVBB (exported|failed)' "<scratch>/exp-$name.log" | head -1 | cut -c1-80)"
done < corpus/local/unity-glb/exports.txt
```

Then `cargo test -p civbb-pipeline --test all -- unity_export:: gltf_import::`.

## Reference renders and Unity parity (ADR 0048)

The host project needs the avatars' shader families (gitignored, installed 2026-11-19): lilToon 2.4.1
(`Packages/jp.lilxyzw.liltoon`, MIT), Poiyomi Toon 7.3.050 and UTS2 2.0.9 shader-only (`Assets/_PoiyomiShaders`,
`Assets/Toon`, unpacked from their `.unitypackage` with GUIDs kept; MIT and Unity-Chan License 2.0). Per export:

```
civbb build corpus/local/unity-glb/<name>.glb --key <key> --unstaged -o <dir>/source.civpkg
civbb-client rig <dir>/source.civpkg --key <key>.pub > <dir>/rig.json
tools/unity-batch.sh --graphics corpus/local/unity-export-vrc Civbb.Exporter.Reference.Render   -civbbAvatar "<prefab asset path>" -civbbOut <abs dir>
civbb-client parity <dir> <dir>/source.civpkg --key <key>.pub --images <dir>/flip
```

`Render` needs a graphics device (`--graphics` drops `-nographics`) and writes `<state>-<view>.png` next to
`rig.json`; `parity` with a directory as the reference scores against them (`"reference": "unity"`). Shader time is pinned
to 0 (ADR 0062), where our runtime samples time-driven material effects.

## Compile check without a licence

```
D="$(unity editors path 6000.3.28f1 --format human)/Editor/Data"
"$D/NetCoreRuntime/dotnet.exe" "$D/DotNetSdkRoslyn/csc.dll" -nologo -noconfig -nostdlib -target:library \
  -langversion:9 -out:<scratch>/standins.dll $(for f in $D/Managed/UnityEngine/*.dll; do echo -r:$f; done) \
  -r:$D/NetStandard/ref/2.1.0/netstandard.dll tools/unity-exporter/Runtime/*.cs
```

Then the same with `-define:UNITY_EDITOR -r:<scratch>/standins.dll -out:<scratch>/exporter.dll` and `tools/unity-exporter/Editor/*.cs`.
