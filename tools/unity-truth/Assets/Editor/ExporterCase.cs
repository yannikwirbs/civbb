//! Exports a generated avatar with the exporter of `tools/unity-exporter`, and records what Unity shows of it (#256): a
//! humanoid whose root is scaled, sampled while a clip moves its body, with renderers and constraints that start switched off,
//! an `EditorOnly` object, and one of each thing the exporter leaves out and has to say so. No SDK and no third-party data,
//! so both files are committed; `crates/pipeline/tests/exporter.rs` imports the one and compares it with the other.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;
using UnityEngine.Animations;
using UnityEngine.Playables;

public static class ExporterCase
{
    const string Folder = "Assets/ExporterCase";

    /// Entry point: `-executeMethod ExporterCase.Record -civbbOut <abs path>/crates/pipeline/tests/unity`; writes
    /// `exporter.glb` and `exporter.json` there.
    public static void Record()
    {
        int exit = 1;
        try
        {
            var args = Environment.GetCommandLineArgs();
            var output = args[Array.IndexOf(args, "-civbbOut") + 1];
            AssetDatabase.DeleteAsset(Folder);
            AssetDatabase.CreateFolder("Assets", Path.GetFileName(Folder));
            var root = new GameObject("Avatar");
            var animator = root.AddComponent<Animator>();
            animator.avatar = Muscles.BuildAvatar(root, false, new[] { 0.5f, 0.5f, 0.5f, 0.5f }, out _, out var bones);
            animator.cullingMode = AnimatorCullingMode.AlwaysAnimate;
            root.transform.localScale = Vector3.one * 1.5f;

            var fx = AnimatorController.CreateAnimatorControllerAtPath(Folder + "/FX.controller");
            Layer(fx, "Body", Asset(fx, Body()));
            Switches(root.transform, fx);
            var other = AnimatorController.CreateAnimatorControllerAtPath(Folder + "/Other.controller");
            Losses(root.transform, fx, other);
            var single = AnimatorController.CreateAnimatorControllerAtPath(Folder + "/Single.controller");
            var only = single.layers;
            only[0].avatarMask = Asset(single, Leg());
            single.layers = only;

            // The exporter's assembly is not referenced by default, so by reflection.
            var write = Type.GetType("Civbb.Exporter.Glb, Civbb.Exporter.Editor", true).GetMethod("Write");
            var layers = new List<(string, string)> { ("FX", AssetDatabase.GetAssetPath(fx)), ("Other", AssetDatabase.GetAssetPath(other)),
                ("Action", AssetDatabase.GetAssetPath(single)), ("Gesture", AssetDatabase.GetAssetPath(single)) };
            var (glb, report) = ((byte[], string))write.Invoke(null, new object[] { root, layers });
            File.WriteAllBytes(Path.Combine(output, "exporter.glb"), glb);
            Debug.Log($"CIVBB exported: {report}");

            // As VRChat builds an avatar.
            foreach (var t in root.GetComponentsInChildren<Transform>(true).Where(t => t != null && t.CompareTag("EditorOnly")).ToList())
            {
                UnityEngine.Object.DestroyImmediate(t.gameObject);
            }
            var graph = PlayableGraph.Create();
            var playable = AnimatorControllerPlayable.Create(graph, fx);
            AnimationPlayableOutput.Create(graph, "o", animator).SetSourcePlayable(playable);
            graph.Evaluate(0.5f);
            var world = Lines(root.GetComponentsInChildren<Transform>(true).Select(t => $"\"{t.name}\": {V(t.position)}"));
            string Drawn() => string.Join(", ", root.GetComponentsInChildren<Renderer>().Where(r => r.enabled).Select(r => $"\"{r.name}\""));
            string before = Drawn();
            playable.SetBool("Show", true);
            graph.Evaluate(0.1f);
            graph.Evaluate(0.1f);
            string after = Drawn();
            graph.Destroy();
            File.WriteAllText(Path.Combine(output, "exporter.json"), $"{{\n  \"unity\": \"{Application.unityVersion}\",\n" +
                $"  \"world\": {{{world}}},\n  \"drawn\": [{before}],\n  \"drawn_with_show\": [{after}]\n}}\n");
            AssetDatabase.DeleteAsset(Folder);
            Debug.Log($"CIVBB recorded the exporter case to {output}");
            exit = 0;
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
        }
        EditorApplication.Exit(exit);
    }

    /// A clip that moves and tilts the body and bends the spine, its body pose baked as curves have it.
    static AnimationClip Body()
    {
        var clip = new AnimationClip { name = "Body" };
        void Hold(string property, float value) =>
            clip.SetCurve("", typeof(Animator), property, AnimationCurve.Constant(0, 1, value));
        var q = Quaternion.Euler(20, 0, 10);
        foreach (var (property, value) in new[] { ("RootT.x", 0.2f), ("RootT.y", 0.8f), ("RootT.z", 0.3f),
            ("RootQ.x", q.x), ("RootQ.y", q.y), ("RootQ.z", q.z), ("RootQ.w", q.w), ("Spine Front-Back", 0.3f) })
        {
            Hold(property, value);
        }
        AnimationUtility.SetAnimationClipSettings(clip, new AnimationClipSettings
        {
            loopTime = true, stopTime = 1,
            loopBlendOrientation = true, loopBlendPositionY = true, loopBlendPositionXZ = true,
            keepOriginalOrientation = true, keepOriginalPositionY = true, keepOriginalPositionXZ = true,
        });
        return clip;
    }

    /// Parts that start switched on or off, some switched by the parameter `Show`, and an object only the Editor has.
    static void Switches(Transform root, AnimatorController fx)
    {
        Part(root, "On");
        Part(root, "Off").enabled = false;
        Part(root, "Later").enabled = false;
        Part(root, "Until");
        var notes = Part(root, "Notes").transform;
        notes.tag = "EditorOnly";
        Part(notes, "Arrow");
        Follow(notes, notes, true);
        Follow(Part(root, "Follows").transform, root, true);
        Follow(Part(root, "Rests").transform, root, false);
        Follow(Part(root, "FollowsLater").transform, root, false);

        var show = Asset(fx, new AnimationClip { name = "Show" });
        void Switch(string path, Type type, float value) =>
            AnimationUtility.SetEditorCurve(show, EditorCurveBinding.FloatCurve(path, type, "m_Enabled"), AnimationCurve.Constant(0, 1, value));
        Switch("Later", typeof(MeshRenderer), 1);
        Switch("Until", typeof(MeshRenderer), 0);
        Switch("FollowsLater", typeof(PositionConstraint), 1);
        fx.AddParameter("Show", AnimatorControllerParameterType.Bool);
        var machine = Layer(fx, "Show", Asset(fx, new AnimationClip { name = "Nothing" }));
        var on = machine.AddState("Shown");
        on.motion = show;
        var t = machine.defaultState.AddTransition(on);
        (t.hasExitTime, t.duration) = (false, 0);
        t.AddCondition(AnimatorConditionMode.If, 0, "Show");
    }

    /// A child with a triangle of its own.
    static MeshRenderer Part(Transform parent, string name)
    {
        var go = new GameObject(name);
        go.transform.SetParent(parent, false);
        go.AddComponent<MeshFilter>().sharedMesh = new Mesh
        {
            name = name, vertices = new[] { Vector3.zero, Vector3.up, Vector3.right }, triangles = new[] { 0, 1, 2 },
        };
        var r = go.AddComponent<MeshRenderer>();
        r.sharedMaterials = new[] { new Material(Shader.Find("Unlit/Color")) { name = name } };
        return r;
    }

    static void Follow(Transform target, Transform source, bool enabled)
    {
        var c = target.gameObject.AddComponent<PositionConstraint>();
        c.AddSource(new ConstraintSource { sourceTransform = source, weight = 1 });
        (c.constraintActive, c.enabled) = (true, enabled);
    }

    /// What the export does not have, each once unless said otherwise, and a material swap on a mesh whose first submesh is
    /// among it. `other` is a second controller, which Unity does not play here.
    static void Losses(Transform root, AnimatorController fx, AnimatorController other)
    {
        // Frames of a blendshape before the last, lines, a material beyond the submeshes, a source outside.
        var on = root.Find("On").GetComponent<MeshFilter>().sharedMesh;
        var none = new Vector3[3];
        on.AddBlendShapeFrame("Two", 50, new[] { Vector3.up, Vector3.up, Vector3.up }, none, none);
        on.AddBlendShapeFrame("Two", 100, new[] { Vector3.right, Vector3.right, Vector3.right }, none, none);
        var slots = Part(root, "Slots");
        var mesh = slots.GetComponent<MeshFilter>().sharedMesh;
        mesh.subMeshCount = 3;
        mesh.SetIndices(new[] { 0, 1 }, MeshTopology.Lines, 0);
        mesh.SetTriangles(new[] { 0, 1, 2 }, 1);
        mesh.SetTriangles(new[] { 0, 2, 1 }, 2);
        slots.sharedMaterials = new[] { "Lines", "First", "Second", "Beyond" }
            .Select(name => new Material(Shader.Find("Unlit/Color")) { name = name }).ToArray();
        root.Find("Follows").GetComponent<PositionConstraint>()
            .AddSource(new ConstraintSource { sourceTransform = new GameObject("Elsewhere").transform, weight = 0 });

        // Two object curves: a mesh, and the material of the lines.
        var machine = fx.layers.Single(l => l.name == "Show").stateMachine;
        var show = (AnimationClip)machine.states.Single(s => s.state.name == "Shown").state.motion;
        var swap = Asset(fx, new Material(Shader.Find("Unlit/Color")) { name = "Swapped" });
        void Set(string path, Type type, string property, UnityEngine.Object value) => AnimationUtility.SetObjectReferenceCurve(show,
            EditorCurveBinding.PPtrCurve(path, type, property), new[] { new ObjectReferenceKeyframe { time = 0, value = value } });
        Set("Slots", typeof(MeshRenderer), "m_Materials.Array.data[0]", swap);
        Set("Slots", typeof(MeshRenderer), "m_Materials.Array.data[2]", swap);
        Set("Off", typeof(MeshFilter), "m_Mesh", Asset(fx, new Mesh { name = "Other" }));

        other.AddParameter("Show", AnimatorControllerParameterType.Int);
        var clip = Asset(other, Body());
        var settings = AnimationUtility.GetAnimationClipSettings(clip);
        (settings.mirror, settings.cycleOffset) = (true, 0.5f);
        (settings.hasAdditiveReferencePose, settings.additiveReferencePoseClip, settings.additiveReferencePoseTime) = (true, clip, 0.25f);
        AnimationUtility.SetAnimationClipSettings(clip, settings);
        Layer(other, "Mirrored", clip);
        other.AddLayer("Synced");
        var layers = other.layers;
        layers[0].avatarMask = Asset(other, Leg());
        layers[1].defaultWeight = 0;
        layers[2].syncedLayerIndex = 1;
        other.layers = layers;
        var from = Asset(other, Body());
        from.name = "From another";
        AnimationUtility.SetAdditiveReferencePose(from, clip, 0.5f);
        Layer(other, "From another", from);

        // A sub-state machine with a behaviour that is not VRChat's and an entry that leads back to itself, where Unity hangs; in
        // it a transition on a missing parameter, and a muted one, which is no loss.
        var states = Layer(other, "Machines", null);
        var sub = states.AddStateMachine("Sub");
        var inside = sub.AddState("Inside");
        sub.AddState("Beside");
        sub.AddStateMachineBehaviour<Noted>();
        sub.AddEntryTransition(sub);
        states.defaultState.AddTransition(sub).hasExitTime = true;
        inside.AddTransition(states.defaultState).AddCondition(AnimatorConditionMode.If, 0, "Gone");
        inside.AddTransition(states.defaultState).mute = true;
    }

    /// A mask that passes the left leg only.
    static AvatarMask Leg()
    {
        var mask = new AvatarMask { name = "Leg" };
        for (var part = AvatarMaskBodyPart.Root; part < AvatarMaskBodyPart.LastBodyPart; part++)
            mask.SetHumanoidBodyPartActive(part, part == AvatarMaskBodyPart.LeftLeg);
        return mask;
    }

    static string Lines(IEnumerable<string> items) => "\n    " + string.Join(",\n    ", items) + "\n  ";

    /// Adds a layer of full weight whose one state plays `motion`.
    static AnimatorStateMachine Layer(AnimatorController c, string name, Motion motion)
    {
        c.AddLayer(name);
        var layers = c.layers;
        layers[layers.Length - 1].defaultWeight = 1;
        c.layers = layers;
        var machine = layers[layers.Length - 1].stateMachine;
        machine.AddState(name).motion = motion;
        return machine;
    }

    static T Asset<T>(AnimatorController c, T o) where T : UnityEngine.Object
    {
        AssetDatabase.AddObjectToAsset(o, c);
        return o;
    }

    static string V(Vector3 v) =>
        "[" + string.Join(", ", new[] { v.x, v.y, v.z }.Select(x => x.ToString("R", CultureInfo.InvariantCulture))) + "]";
}
