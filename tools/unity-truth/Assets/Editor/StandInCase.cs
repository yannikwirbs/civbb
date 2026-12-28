//! Exports a generated avatar whose VRChat components come from a `.unitypackage`, in a project without the SDK (#217, ADR
//! 0258). The components are written here as text, as VRChat's files have them: field names, and script references by fileID
//! to a DLL. The package goes through the exporter's rewriting before it is unpacked, so what the export has was read by the
//! stand-ins. No SDK and no third-party data; `crates/pipeline/tests/standin.rs` imports the export and checks each part.
//! Two more exports are of a humanoid with a descriptor and nothing else, whose standard colliders are sized (ADR 0259).
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;

public static class StandInCase
{
    const string Folder = "Assets/StandInCase";

    /// Where the rewriting puts the SDK's assets that it adds.
    const string Added = "Assets/CivbbStandIns";

    /// The guid of a DLL that nobody has.
    const string Dll = "0123456789abcdef0123456789abcdef";

    /// The fileIDs that VRChat's files have for these classes.
    const int Descriptor = 542108242, Driver = -706344726, Tracking = -646210727, LayerControl = -1936262289,
        PlayableControl = 1852460640, Locomotion = -453519674, Menu = -340790334, Parameters = -1506855854,
        PhysBone = 1661641543, PhysBoneCollider = -1631200402, Sender = -802764141, Receiver = -1450912254,
        ParentConstraint = 575728033;

    /// Entry point: `-executeMethod StandInCase.Record -civbbOut <abs path>/crates/pipeline/tests/unity`; writes `standin.glb`,
    /// `standin-body.glb` and `standin-stored.glb` there.
    public static void Record()
    {
        int exit = 1;
        try
        {
            var args = Environment.GetCommandLineArgs();
            var output = args[Array.IndexOf(args, "-civbbOut") + 1];
            var package = Path.GetFullPath(FileUtil.GetUniqueTempPathInProject() + ".unitypackage");
            Pack(package, Assets());
            // The exporter's assembly is not referenced by default, so by reflection.
            Type Exporter(string name) => Type.GetType($"Civbb.Exporter.{name}, Civbb.Exporter.Editor", true);
            AssetDatabase.DeleteAsset(Added);
            var rewritten = (string)Exporter("StandInPackage").GetMethod("Rewrite").Invoke(null, new object[] { package });
            Unpack(rewritten);
            AssetDatabase.Refresh();

            void Export(GameObject avatar, string file)
            {
                var (glb, report) = ((byte[], string))Exporter("Glb").GetMethod("Write")
                    .Invoke(null, new object[] { avatar, new List<(string, string)>() });
                File.WriteAllBytes(Path.Combine(output, file), glb);
                Debug.Log($"CIVBB exported: {report}");
            }
            var root = PrefabUtility.LoadPrefabContents(Folder + "/Avatar.prefab");
            Export(root, "standin.glb");
            PrefabUtility.UnloadPrefabContents(root);
            foreach (var partly in new[] { false, true })
            {
                var body = Body(partly);
                Export(body, partly ? "standin-stored.glb" : "standin-body.glb");
                UnityEngine.Object.DestroyImmediate(body);
            }
            AssetDatabase.DeleteAsset(Folder);
            AssetDatabase.DeleteAsset(Added);
            exit = 0;
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
        }
        EditorApplication.Exit(exit);
    }

    /// A humanoid, scaled, whose bones point anywhere, with a descriptor that stores no collider. `partly`: the left hand
    /// stores one, the torso's is disabled, and the eyes, toes and right middle finger are not mapped.
    internal static GameObject Body(bool partly)
    {
        var root = new GameObject("Avatar");
        var animator = root.AddComponent<Animator>();
        var unmapped = !partly ? null : new[] { "LeftEye", "RightEye", "LeftToes", "RightToes", "RightMiddleProximal",
            "RightMiddleIntermediate", "RightMiddleDistal" };
        animator.avatar = Muscles.BuildAvatar(root, true, new[] { 0.5f, 0.5f, 0.5f, 0.5f }, out _, out var bones, unmapped);
        root.transform.localScale = Vector3.one * 1.5f;
        var descriptor = new SerializedObject(root.AddComponent(
            Type.GetType("Civbb.Exporter.StandIns.VRCAvatarDescriptor, Civbb.Exporter.StandIns", true)));
        // Above the eyes, which are used when they are mapped.
        descriptor.FindProperty("ViewPosition").vector3Value = new Vector3(0, 1.85f, 0.1f);
        if (partly)
        {
            var hand = descriptor.FindProperty("collider_handL");
            hand.FindPropertyRelative("state").enumValueIndex = 1;
            hand.FindPropertyRelative("transform").objectReferenceValue = bones["LeftHand"];
            hand.FindPropertyRelative("radius").floatValue = 0.123f;
            hand.FindPropertyRelative("height").floatValue = 0.5f;
            hand.FindPropertyRelative("position").vector3Value = new Vector3(0.1f, 0.2f, 0.3f);
            hand.FindPropertyRelative("rotation").quaternionValue = Quaternion.identity;
            descriptor.FindProperty("collider_torso").FindPropertyRelative("state").enumValueIndex = 2;
        }
        descriptor.ApplyModifiedPropertiesWithoutUndo();
        return root;
    }

    /// The package's assets: Unity writes those without VRChat's parts, which are then put into their text.
    static List<(string guid, string path, string text, string meta)> Assets()
    {
        AssetDatabase.DeleteAsset(Folder);
        AssetDatabase.CreateFolder("Assets", Path.GetFileName(Folder));
        var mesh = new Mesh { name = "Body", vertices = new[] { Vector3.zero, Vector3.up, Vector3.right }, triangles = new[] { 0, 1, 2 } };
        foreach (var shape in new[] { "Closed", "Silence", "Open" })
        {
            mesh.AddBlendShapeFrame(shape, 100, new[] { Vector3.up, Vector3.up, Vector3.up }, null, null);
        }
        AssetDatabase.CreateAsset(mesh, Folder + "/Body.asset");
        AssetDatabase.CreateAsset(new Material(Shader.Find("Unlit/Color")), Folder + "/Body.mat");
        var clip = new AnimationClip();
        AnimationUtility.SetEditorCurve(clip, EditorCurveBinding.FloatCurve("Ribbon", typeof(MeshRenderer), "m_Enabled"),
            AnimationCurve.Constant(0, 1, 1));
        AssetDatabase.CreateAsset(clip, Folder + "/Ribbon.anim");
        var fx = AnimatorController.CreateAnimatorControllerAtPath(Folder + "/FX.controller");
        foreach (var (name, type) in new[] { ("Mood", AnimatorControllerParameterType.Int), ("Wave", AnimatorControllerParameterType.Float),
            ("Hat", AnimatorControllerParameterType.Bool), ("Near", AnimatorControllerParameterType.Float) })
        {
            fx.AddParameter(name, type);
        }
        fx.layers[0].stateMachine.AddState("Behaves").motion = clip;
        var sdk = SdkStates(fx);
        AssetDatabase.SaveAssets();
        // The placeholders stay out of the package: the controller's text names the SDK's guids in their place.
        var swaps = sdk.Select(p => (from: AssetDatabase.AssetPathToGUID(p.file), p.to)).ToList();

        var assets = new List<(string guid, string path, string text, string meta)>();
        foreach (var file in new[] { "Body.asset", "Body.mat", "Ribbon.anim", "FX.controller" }.Select(f => $"{Folder}/{f}"))
        {
            var text = File.ReadAllText(file).Replace("\r", "");
            assets.Add((AssetDatabase.AssetPathToGUID(file), file, text, File.ReadAllText(file + ".meta")));
        }
        AssetDatabase.DeleteAsset(Folder);
        string Guid(string file) => assets.Single(a => a.path == $"{Folder}/{file}").guid;
        void Edit(string file, Func<string, string> edit)
        {
            int i = assets.FindIndex(a => a.path == $"{Folder}/{file}");
            assets[i] = (assets[i].guid, assets[i].path, edit(assets[i].text), assets[i].meta);
        }
        void Add(string guid, string file, string text) => assets.Add((guid, $"{Folder}/{file}", text, $"fileFormatVersion: 2\nguid: {guid}\n"));

        // Long references are broken over two lines, as Unity does in clips.
        Edit("Ribbon.anim", text => Swap(Swap(text, "classID: 23\n", "classID: 114\n"), "script: {fileID: 0}",
            $"script: {{fileID: {PhysBone}, guid: {Dll},\n      type: 3}}").Replace("typeID: 23\n", "typeID: 114\n"));
        Edit("FX.controller", text =>
        {
            text = swaps.Aggregate(text, (t, p) => Swap(t, p.from, p.to));
            // Only the state that behaves gets the behaviours.
            var state = text.Split(new[] { "--- " }, StringSplitOptions.None).Single(part => part.Contains("m_Name: Behaves\n"));
            return text.Replace(state, Swap(state, "m_StateMachineBehaviours: []", "m_StateMachineBehaviours:" +
                string.Concat(Enumerable.Range(1, 5).Select(i => $"\n  - {{fileID: {i}}}")))) + Behaviours;
        });
        Add("a0000000000000000000000000000001", "Parameters.asset", Head + Script(11400000, 0, Parameters) + ParameterFields);
        Add("a0000000000000000000000000000002", "Menu.asset", Head + Script(11400000, 0, Menu) + MenuFields);
        Add("a0000000000000000000000000000003", "Page.asset", Head + Script(11400000, 0, Menu) + PageFields);
        Add("a0000000000000000000000000000004", "Avatar.prefab", Prefab(Guid("Body.asset"), Guid("Body.mat"), Guid("FX.controller")));
        return assets;
    }

    /// A second layer whose states play what the SDK has: two clips, its prone tree, and behind its left hand's mask. One
    /// tree also has a clip of a guid that nobody knows. Gives each placeholder's file and the guid to name instead.
    static List<(string file, string to)> SdkStates(AnimatorController fx)
    {
        var swaps = new List<(string, string)>();
        T Placeholder<T>(T asset, string file, string guid) where T : UnityEngine.Object
        {
            AssetDatabase.CreateAsset(asset, $"{Folder}/{file}");
            swaps.Add(($"{Folder}/{file}", guid));
            return asset;
        }
        var walk = Placeholder(new AnimationClip(), "Walk.anim", "37dab4a2c63deb643bc9de4da0d212ed");
        var wave = Placeholder(new AnimationClip(), "Wave.anim", "60873c431a64a744d87a5ad1e20bf886");
        var nobody = Placeholder(new AnimationClip(), "Nobody.anim", "deadbeefdeadbeefdeadbeefdeadbeef");
        var prone = Placeholder(new BlendTree(), "Prone.asset", "667633d86ecc9c0408e81156d77d9a83");
        var mask = Placeholder(new AvatarMask(), "Left.mask", "7ff0199655202a04eb175de45a6e078a");
        fx.AddLayer("Sdk");
        var layers = fx.layers;
        layers[1].avatarMask = mask;
        fx.layers = layers;
        var machine = layers[1].stateMachine;
        machine.AddState("Walk").motion = walk;
        machine.AddState("Wave").motion = wave;
        machine.AddState("Prone").motion = prone;
        var tree = new BlendTree { name = "Unknown", blendParameter = "Wave", hideFlags = HideFlags.HideInHierarchy };
        AssetDatabase.AddObjectToAsset(tree, fx);
        tree.AddChild(nobody);
        tree.AddChild(walk);
        machine.AddState("Unknown").motion = tree;
        return swaps;
    }

    static string Swap(string text, string from, string to) =>
        text.Contains(from) ? text.Replace(from, to) : throw new InvalidOperationException($"Unity's text has no `{from}`");

    const string Head = "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n";

    /// The start of a component, state behaviour or asset of one of VRChat's classes; its fields follow.
    static string Script(long id, long gameObject, int script, bool enabled = true) =>
        $"--- !u!114 &{id}\nMonoBehaviour:\n  m_ObjectHideFlags: 0\n  m_CorrespondingSourceObject: {{fileID: 0}}\n" +
        $"  m_PrefabInstance: {{fileID: 0}}\n  m_PrefabAsset: {{fileID: 0}}\n  m_GameObject: {{fileID: {gameObject}}}\n" +
        $"  m_Enabled: {(enabled ? 1 : 0)}\n  m_EditorHideFlags: 0\n  m_Script: {{fileID: {script}, guid: {Dll}, type: 3}}\n" +
        "  m_Name: \n  m_EditorClassIdentifier: \n";

    static readonly string Behaviours = Script(1, 0, Driver) + @"  parameters:
  - type: 0
    name: Mood
    source:
    value: 3
    valueMin: 0
    valueMax: 0
    chance: 0
    convertRange: 0
    sourceMin: 0
    sourceMax: 0
    destMin: 0
    destMax: 0
  - type: 1
    name: Mood
    value: -1
  - type: 2
    name: Wave
    valueMin: 0.25
    valueMax: 0.75
    chance: 0.5
  - type: 3
    name: Near
    source: Wave
    convertRange: 1
    sourceMin: 0
    sourceMax: 1
    destMin: -1
    destMax: 2
  localOnly: 1
  debugString:
".Replace("\r", "") + Script(2, 0, Tracking) + @"  trackingHead: 2
  trackingLeftHand: 1
  trackingRightHand: 0
  trackingHip: 0
  trackingLeftFoot: 0
  trackingRightFoot: 0
  trackingLeftFingers: 0
  trackingRightFingers: 2
  trackingEyes: 0
  trackingMouth: 1
  debugString:
".Replace("\r", "") + Script(3, 0, Locomotion) + "  disableLocomotion: 1\n  debugString: \n" +
        Script(4, 0, LayerControl) + "  playable: 1\n  layer: 0\n  goalWeight: 0.5\n  blendDuration: 0.25\n  debugString: \n" +
        Script(5, 0, PlayableControl) + "  layer: 0\n  goalWeight: 1\n  blendDuration: 0.75\n  debugString: \n";

    static readonly string ParameterFields = @"  isEmpty: 0
  parameters:
  - name: Mood
    valueType: 0
    saved: 1
    defaultValue: 2
    networkSynced: 1
  - name: Wave
    valueType: 1
    saved: 0
    defaultValue: 0.5
  - name: Hat
    valueType: 2
    saved: 1
    defaultValue: 1
    networkSynced: 0
".Replace("\r", "");

    /// A control as VRChat's menus have it.
    static string Control(string name, int type, string parameter, float value, string submenu = "{fileID: 0}", params string[] sub) =>
        $"  - name: {name}\n    icon: {{fileID: 0}}\n    type: {type}\n    parameter:\n      name: {parameter}\n    value: {value}\n" +
        $"    style: 0\n    subMenu: {submenu}\n    subParameters:{(sub.Length == 0 ? " []" : "")}\n" +
        string.Concat(sub.Select(s => $"    - name: {s}\n")) + "    labels: []\n";

    static readonly string MenuFields = "  controls:\n" + Control("Cheer", 101, "Mood", 4) + Control("Hat", 102, "Hat", 1) +
        Control("More", 103, "", 1, "{fileID: 11400000, guid: a0000000000000000000000000000003, type: 2}");

    static readonly string PageFields = "  controls:\n" + Control("Two", 201, "", 1, sub: new[] { "Wave", "Near" }) +
        Control("Four", 202, "", 1, sub: new[] { "Wave", "Near", "Wave", "Near" }) + Control("Dial", 203, "Hat", 1, sub: new[] { "Wave" });

    /// The avatar. An object `n` has the ids `n` * 100 + 1 for itself, + 2 for its transform, and + 3 on for its components.
    static string Prefab(string mesh, string material, string fx)
    {
        var s = new StringBuilder(Head);
        var objects = new (string name, int parent, string at, int components)[]
        {
            ("Avatar", 0, "{x: 0, y: 0, z: 0}", 1), ("Body", 1, "{x: 0, y: 0, z: 0}", 1), ("LeftEye", 1, "{x: -0.03, y: 1.5, z: 0.1}", 0),
            ("RightEye", 1, "{x: 0.03, y: 1.5, z: 0.1}", 0), ("Tail", 1, "{x: 0, y: 1, z: -0.1}", 1), ("TailMid", 5, "{x: 0, y: 0, z: -0.2}", 0),
            ("TailTip", 6, "{x: 0, y: 0, z: -0.2}", 0), ("Ribbon", 1, "{x: 0, y: 1.6, z: 0}", 1), ("RibbonTip", 8, "{x: 0, y: -0.2, z: 0}", 0),
            ("Unused", 1, "{x: 0, y: 1.6, z: 0}", 1), ("Hand", 1, "{x: -0.6, y: 1.2, z: 0}", 4), ("Held", 1, "{x: 0.5, y: 0, z: 0}", 1),
        };
        for (int n = 1; n <= objects.Length; n++)
        {
            var (name, parent, at, components) = objects[n - 1];
            var children = Enumerable.Range(1, objects.Length).Where(c => objects[c - 1].parent == n).Select(c => $"\n  - {{fileID: {c}02}}").ToList();
            s.Append($"--- !u!1 &{n}01\nGameObject:\n  m_ObjectHideFlags: 0\n  serializedVersion: 6\n  m_Component:\n" +
                string.Concat(Enumerable.Range(2, components + 1).Select(c => $"  - component: {{fileID: {n}0{c}}}\n")) +
                $"  m_Layer: 0\n  m_Name: {name}\n  m_TagString: Untagged\n  m_IsActive: 1\n" +
                $"--- !u!4 &{n}02\nTransform:\n  m_ObjectHideFlags: 0\n  m_GameObject: {{fileID: {n}01}}\n" +
                $"  m_LocalRotation: {{x: 0, y: 0, z: 0, w: 1}}\n  m_LocalPosition: {at}\n  m_LocalScale: {{x: 1, y: 1, z: 1}}\n" +
                $"  m_Children:{(children.Count == 0 ? " []" : string.Concat(children))}\n" +
                $"  m_Father: {{fileID: {(parent == 0 ? "0" : parent + "02")}}}\n");
        }
        s.Append(Script(103, 101, Descriptor) + $@"  Name:
  ViewPosition: {{x: 0.01, y: 1.5, z: 0.12}}
  Animations: 0
  ScaleIPD: 1
  lipSync: 3
  lipSyncJawBone: {{fileID: 0}}
  VisemeSkinnedMesh: {{fileID: 203}}
  MouthOpenBlendShapeName: Facial_Blends.Jaw_Down
  VisemeBlendShapes:
  - Silence
  - ''
  - ''
  - ''
  - ''
  - ''
  - ''
  - ''
  - ''
  - ''
  - Open
  unityVersion:
  portraitCameraPositionOffset: {{x: 0, y: 0, z: 0}}
  customExpressions: 1
  expressionsMenu: {{fileID: 11400000, guid: a0000000000000000000000000000002, type: 2}}
  expressionParameters: {{fileID: 11400000, guid: a0000000000000000000000000000001, type: 2}}
  enableEyeLook: 1
  customEyeLookSettings:
    eyeMovement:
      confidence: 0.5
      excitement: 0.5
    leftEye: {{fileID: 302}}
    rightEye: {{fileID: 402}}
    eyesLookingStraight:
      linked: 1
      left: {{x: 0, y: 0, z: 0, w: 1}}
      right: {{x: 0, y: 0, z: 0, w: 1}}
    eyesLookingUp:
      linked: 1
      left: {{x: -0.08715574, y: 0, z: 0, w: 0.9961947}}
      right: {{x: -0.08715574, y: 0, z: 0, w: 0.9961947}}
    eyesLookingDown:
      linked: 1
      left: {{x: 0.17364818, y: 0, z: 0, w: 0.9848077}}
      right: {{x: 0.17364818, y: 0, z: 0, w: 0.9848077}}
    eyesLookingLeft:
      linked: 1
      left: {{x: 0, y: -0.25881904, z: 0, w: 0.9659258}}
      right: {{x: 0, y: -0.25881904, z: 0, w: 0.9659258}}
    eyesLookingRight:
      linked: 1
      left: {{x: 0, y: 0.2164396, z: 0, w: 0.976296}}
      right: {{x: 0, y: 0.2164396, z: 0, w: 0.976296}}
    eyelidType: 2
    upperLeftEyelid: {{fileID: 0}}
    eyelidsSkinnedMesh: {{fileID: 203}}
    eyelidsBlendshapes: 00000000ffffffffffffffff
  customizeAnimationLayers: 1
  baseAnimationLayers:
{Layer(0, "{fileID: 0}")}{Layer(2, "{fileID: 0}")}{Layer(3, "{fileID: 0}")}{Layer(4, "{fileID: 0}")}{Layer(5, $"{{fileID: 9100000, guid: {fx}, type: 2}}")}  specialAnimationLayers:
{Layer(6, "{fileID: 0}")}{Layer(7, "{fileID: 0}")}{Layer(8, "{fileID: 0}")}  AnimationPreset: {{fileID: 0}}
  animationHashSet: []
  autoFootsteps: 1
  autoLocomotion: 1
".Replace("\r", ""));
        s.Append($"--- !u!137 &203\nSkinnedMeshRenderer:\n  m_ObjectHideFlags: 0\n  m_GameObject: {{fileID: 201}}\n  m_Enabled: 1\n" +
            $"  m_Materials:\n  - {{fileID: 2100000, guid: {material}, type: 2}}\n  m_Mesh: {{fileID: 4300000, guid: {mesh}, type: 2}}\n" +
            "  m_Bones: []\n  m_RootBone: {fileID: 0}\n");
        // What a file does not say has the class's own default: the second chain says little.
        s.Append(Script(503, 501, PhysBone) + @"  foldout_transforms: 1
  version: 1
  integrationType: 1
  rootTransform: {fileID: 0}
  ignoreTransforms:
  - {fileID: 702}
  endpointPosition: {x: 0.1, y: 0.2, z: -0.3}
  multiChildType: 2
  pull: 0.3
  pullCurve:
    serializedVersion: 2
    m_Curve:
    - serializedVersion: 3
      time: 0
      value: 1
      inSlope: -0.5
      outSlope: -0.5
      tangentMode: 0
      weightedMode: 0
      inWeight: 0
      outWeight: 0
    - serializedVersion: 3
      time: 1
      value: 0.5
      inSlope: -0.5
      outSlope: -0.5
      tangentMode: 0
      weightedMode: 0
      inWeight: 0
      outWeight: 0
    m_PreInfinity: 2
    m_PostInfinity: 2
    m_RotationOrder: 4
  spring: 0.4
  stiffness: 0.1
  gravity: 0.15
  gravityFalloff: 0.6
  immobileType: 1
  immobile: 0.7
  allowCollision: 2
  collisionFilter:
    allowSelf: 0
    allowOthers: 1
  radius: 0.05
  colliders:
  - {fileID: 1103}
  limitType: 3
  maxAngleX: 30
  maxAngleZ: 20
  limitRotation: {x: 10, y: 0, z: 0}
  allowGrabbing: 2
  grabFilter:
    allowSelf: 1
    allowOthers: 0
  allowPosing: 2
  poseFilter:
    allowSelf: 0
    allowOthers: 0
  maxStretch: 0.35
  maxSquish: 0.25
  parameter: Tail
".Replace("\r", ""));
        s.Append(Script(803, 801, PhysBone, false) + "  version: 0\n  pull: 0.8\n  rootTransform: {fileID: 0}\n");
        s.Append(Script(1003, 1001, PhysBone, false) + "  version: 0\n  pull: 0.8\n");
        s.Append(Script(1103, 1101, PhysBoneCollider) + @"  rootTransform: {fileID: 0}
  shapeType: 1
  insideBounds: 1
  radius: 0.06
  height: 0.3
  position: {x: 0.01, y: 0.02, z: 0.03}
  rotation: {x: 0, y: 0, z: 0.6, w: 0.8}
  bonesAsSpheres: 0
".Replace("\r", ""));
        // A global one (ADR 0264) that no chain names: for others only, on avatars.
        s.Append(Script(1106, 1101, PhysBoneCollider) + @"  rootTransform: {fileID: 0}
  shapeType: 0
  insideBounds: 0
  radius: 0.04
  height: 2
  position: {x: 0, y: 0.1, z: 0}
  rotation: {x: 0, y: 0, z: 0, w: 1}
  bonesAsSpheres: 0
  globalCollision: 2
  globalCollisionAllowSelf: 0
  globalCollisionAllowOthers: 1
  globalCollisionFlags: 1
".Replace("\r", ""));
        s.Append(Script(1104, 1101, Sender) + @"  rootTransform: {fileID: 0}
  shapeType: 0
  radius: 0.07
  height: 2
  position: {x: 0.04, y: 0, z: 0}
  rotation: {x: 0, y: 0, z: 0, w: 1}
  localOnly: 1
  collisionTags:
  - Hand
  - Petting
".Replace("\r", ""));
        s.Append(Script(1105, 1101, Receiver) + @"  rootTransform: {fileID: 502}
  shapeType: 1
  radius: 0.2
  height: 0.9
  position: {x: 0, y: 0.5, z: 0}
  rotation: {x: 0, y: 0, z: 0, w: 1}
  localOnly: 0
  collisionTags:
  - Petting
  allowSelf: 0
  allowOthers: 1
  receiverType: 2
  parameter: Near
  minVelocity: 0.3
".Replace("\r", ""));
        string Source(int i, string transform, string weight, string position, string rotation) =>
            $"    source{i}:\n      SourceTransform: {transform}\n      Weight: {weight}\n      ParentPositionOffset: {position}\n" +
            $"      ParentRotationOffset: {rotation}\n";
        const string zero = "{x: 0, y: 0, z: 0}";
        s.Append(Script(1203, 1201, ParentConstraint) + "  IsActive: 1\n  GlobalWeight: 0.75\n  TargetTransform: {fileID: 0}\n" +
            "  SolveInLocalSpace: 0\n  FreezeToWorld: 0\n  RebakeOffsetsWhenUnfrozen: 0\n  Locked: 1\n  Sources:\n" +
            Source(0, "{fileID: 1102}", "1", "{x: 0.1, y: 0.2, z: 0.3}", "{x: 0, y: 90, z: 0}") + Source(1, "{fileID: 502}", "0.5", zero, zero) +
            string.Concat(Enumerable.Range(2, 14).Select(i => Source(i, "{fileID: 0}", "0", zero, zero))) +
            "    totalLength: 2\n    overflowList: []\n  PositionAtRest: {x: 0.5, y: 0.6, z: 0.7}\n  RotationAtRest: {x: 0, y: 0, z: 90}\n" +
            "  AffectsPositionX: 1\n  AffectsPositionY: 1\n  AffectsPositionZ: 1\n" +
            "  AffectsRotationX: 1\n  AffectsRotationY: 1\n  AffectsRotationZ: 1\n");
        return s.ToString();
    }

    static string Layer(int type, string controller) => $"  - isEnabled: 0\n    type: {type}\n    animatorController: {controller}\n" +
        $"    mask: {{fileID: 0}}\n    isDefault: {(controller == "{fileID: 0}" ? 1 : 0)}\n";

    static void Pack(string path, List<(string guid, string path, string text, string meta)> assets)
    {
        using var to = new GZipStream(File.Create(path), System.IO.Compression.CompressionLevel.Optimal);
        void Entry(string name, string text)
        {
            var body = Encoding.UTF8.GetBytes(text);
            var header = new byte[512];
            void Put(int at, string s) => Encoding.ASCII.GetBytes(s).CopyTo(header, at);
            Put(0, name);
            Put(124, Convert.ToString(body.Length, 8).PadLeft(11, '0'));
            Put(156, "0");
            Put(148, Checksum(header));
            to.Write(header, 0, 512);
            to.Write(body, 0, body.Length);
            to.Write(new byte[511], 0, (512 - body.Length % 512) % 512);
        }
        foreach (var a in assets)
        {
            Entry(a.guid + "/asset", a.text);
            Entry(a.guid + "/asset.meta", a.meta);
            Entry(a.guid + "/pathname", a.path);
        }
        to.Write(new byte[1024], 0, 1024);
    }

    static string Checksum(byte[] header) =>
        Convert.ToString(header.Where((_, i) => i < 148 || i >= 156).Sum(b => b) + 8 * ' ', 8).PadLeft(6, '0') + "\0 ";

    /// Writes a package's assets where they belong; importing one runs beyond this method.
    static void Unpack(string path)
    {
        using var from = new GZipStream(File.OpenRead(path), CompressionMode.Decompress);
        var all = new MemoryStream();
        from.CopyTo(all);
        var tar = all.ToArray();
        string Text(int at, int length) => Encoding.ASCII.GetString(tar, at, length).Split('\0')[0];
        var entries = new Dictionary<string, byte[]>();
        for (int at = 0; tar[at] != 0;)
        {
            if (Text(at + 148, 6) != Checksum(tar.Skip(at).Take(512).ToArray()).Substring(0, 6))
            {
                throw new InvalidDataException($"wrong checksum of {Text(at, 100)}");
            }
            int size = Convert.ToInt32(Text(at + 124, 12), 8);
            entries[Text(at, 100)] = tar.Skip(at + 512).Take(size).ToArray();
            at += 512 + (size + 511) / 512 * 512;
        }
        foreach (var guid in entries.Keys.Select(k => k.Split('/')[0]).Distinct())
        {
            var file = Encoding.UTF8.GetString(entries[guid + "/pathname"]);
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllBytes(file, entries[guid + "/asset"]);
            File.WriteAllBytes(file + ".meta", entries[guid + "/asset.meta"]);
        }
    }
}
