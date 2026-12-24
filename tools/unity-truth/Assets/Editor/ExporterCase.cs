//! Exports a generated avatar with the exporter of `tools/unity-exporter`, and records what Unity shows of it (#256): a
//! humanoid whose root is scaled, sampled while a clip moves its body, with renderers and constraints that start switched off
//! and an `EditorOnly` object. No SDK and no third-party data, so both files are
//! committed; `crates/pipeline/tests/exporter.rs` imports the one and compares it with the other.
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

            // The exporter's assembly is not referenced by default, so by reflection.
            var write = Type.GetType("Civbb.Exporter.Glb, Civbb.Exporter.Editor", true).GetMethod("Write");
            var layers = new List<(string, string)> { ("FX", AssetDatabase.GetAssetPath(fx)) };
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
