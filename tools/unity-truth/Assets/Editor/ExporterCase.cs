//! Exports a generated avatar with the exporter of `tools/unity-exporter`, and records what Unity shows of it (#256): a
//! humanoid whose root is scaled, sampled while a clip moves its body. No SDK and no third-party data, so both files are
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

            // The exporter's assembly is not referenced by default, so by reflection.
            var write = Type.GetType("Civbb.Exporter.Glb, Civbb.Exporter.Editor", true).GetMethod("Write");
            var layers = new List<(string, string)> { ("FX", AssetDatabase.GetAssetPath(fx)) };
            var (glb, report) = ((byte[], string))write.Invoke(null, new object[] { root, layers });
            File.WriteAllBytes(Path.Combine(output, "exporter.glb"), glb);
            Debug.Log($"CIVBB exported: {report}");

            var graph = PlayableGraph.Create();
            AnimationPlayableOutput.Create(graph, "o", animator).SetSourcePlayable(AnimatorControllerPlayable.Create(graph, fx));
            graph.Evaluate(0.5f);
            var all = root.GetComponentsInChildren<Transform>(true);
            var world = string.Join(",\n    ", all.Select(t => $"\"{t.name}\": {V(t.position)}"));
            graph.Destroy();
            File.WriteAllText(Path.Combine(output, "exporter.json"),
                $"{{\n  \"unity\": \"{Application.unityVersion}\",\n  \"world\": {{\n    {world}\n  }}\n}}\n");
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

    /// Adds a layer of full weight whose one state plays `motion`.
    static void Layer(AnimatorController c, string name, Motion motion)
    {
        c.AddLayer(name);
        var layers = c.layers;
        layers[layers.Length - 1].defaultWeight = 1;
        c.layers = layers;
        layers[layers.Length - 1].stateMachine.AddState(name).motion = motion;
    }

    static T Asset<T>(AnimatorController c, T o) where T : UnityEngine.Object
    {
        AssetDatabase.AddObjectToAsset(o, c);
        return o;
    }

    static string V(Vector3 v) =>
        "[" + string.Join(", ", new[] { v.x, v.y, v.z }.Select(x => x.ToString("R", CultureInfo.InvariantCulture))) + "]";
}
