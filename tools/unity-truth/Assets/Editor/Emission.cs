// Records what clips on `_EmissionColor` do (#281): the colour a shader gets, alpha included, when they animate only some of its
// components, and whether the Standard shader glows without its `_EMISSION` keyword. The clips go through an asset file.
// `tools/unity-batch.sh --graphics tools/unity-truth Emission.Record -civbbOut <abs json>`.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;
using UnityEngine.Animations;
using UnityEngine.Playables;
using UnityEngine.Rendering;
using Object = UnityEngine.Object;

public static class Emission
{
    const string Folder = "Assets/EmissionClips";
    static readonly Color Saved = new Color(0.5f, 2, 0.2f, 0.75f);
    static readonly Dictionary<char, float> Keys = new Dictionary<char, float> { ['r'] = 1, ['g'] = 0.5f, ['b'] = 3, ['a'] = 0.25f };
    static Camera camera;

    static string N(Color c) =>
        "[" + string.Join(", ", new[] { c.r, c.g, c.b, c.a }.Select(x => x.ToString("R", CultureInfo.InvariantCulture))) + "]";

    // A clip that holds `Keys` on `components` of the colour, written to a file and read back.
    static AnimationClip Clip(string components)
    {
        var clip = new AnimationClip();
        foreach (var c in components)
            AnimationUtility.SetEditorCurve(clip, EditorCurveBinding.FloatCurve("", typeof(MeshRenderer), "material._EmissionColor." + c),
                AnimationCurve.Constant(0, 1, Keys[c]));
        var path = $"{Folder}/{components}.anim";
        AssetDatabase.CreateAsset(clip, path);
        AssetDatabase.SaveAssets();
        Resources.UnloadAsset(clip);
        AssetDatabase.ImportAsset(path, ImportAssetOptions.ForceUpdate);
        return AssetDatabase.LoadAssetAtPath<AnimationClip>(path);
    }

    // A layer for each of `clips` ("" has none), each with the components one clip animates.
    static string Case(string shader, bool keyword, params string[] clips)
    {
        var go = GameObject.CreatePrimitive(PrimitiveType.Quad);
        var material = new Material(Shader.Find(shader));
        material.SetColor("_EmissionColor", Saved);
        if (shader == "Standard") material.SetColor("_Color", Color.black);
        if (keyword) material.EnableKeyword("_EMISSION");
        go.GetComponent<MeshRenderer>().sharedMaterial = material;
        var graph = PlayableGraph.Create();
        if (clips.Length > 0)
        {
            var controller = new AnimatorController();
            for (int i = 0; i < clips.Length; i++)
            {
                controller.AddLayer("L" + i);
                controller.layers[i].stateMachine.AddState("S").motion = Clip(clips[i]);
            }
            var layers = controller.layers;
            foreach (var l in layers) l.defaultWeight = 1;
            controller.layers = layers;
            var output = AnimationPlayableOutput.Create(graph, "o", go.AddComponent<Animator>());
            output.SetSourcePlayable(AnimatorControllerPlayable.Create(graph, controller));
            graph.Evaluate(0);
            graph.Evaluate(0.1f);
        }
        camera.Render();
        RenderTexture.active = camera.targetTexture;
        var image = new Texture2D(8, 8, TextureFormat.RGBAFloat, false);
        image.ReadPixels(new Rect(0, 0, 8, 8), 0, 0);
        var line = $"    {{\"shader\": \"{shader}\", \"keyword\": {(keyword ? "true" : "false")}, " +
            $"\"clips\": [{string.Join(", ", clips.Select(c => $"\"{c}\""))}], \"shown\": {N(image.GetPixel(4, 4))}}}";
        graph.Destroy();
        Object.DestroyImmediate(go);
        return line;
    }

    public static void Record()
    {
        int code = 1;
        var space = PlayerSettings.colorSpace;
        try
        {
            var args = Environment.GetCommandLineArgs();
            PlayerSettings.colorSpace = ColorSpace.Linear;
            AssetDatabase.CreateFolder("Assets", Path.GetFileName(Folder));
            camera = new GameObject("camera").AddComponent<Camera>();
            camera.transform.position = new Vector3(0, 0, -5);
            camera.targetTexture = new RenderTexture(8, 8, 24, RenderTextureFormat.ARGBFloat);
            (camera.orthographic, camera.orthographicSize) = (true, 0.1f);
            (camera.clearFlags, camera.backgroundColor) = (CameraClearFlags.SolidColor, Color.clear);
            RenderSettings.ambientMode = AmbientMode.Flat;
            RenderSettings.ambientLight = Color.black;
            RenderSettings.reflectionIntensity = 0;
            const string plain = "Hidden/CIVBB/Emission";
            var cases = new List<string>
            {
                Case(plain, false),
                Case(plain, false, "rgba"),
                Case(plain, false, "rgb"),
                Case(plain, false, "g"),
                Case(plain, false, "a"),
                Case(plain, false, "rgb", "a"),
                Case("Standard", true),
                Case("Standard", false),
                Case("Standard", true, "rgb"),
                Case("Standard", false, "rgb"),
            };
            var standard = Shader.Find("Standard");
            var flags = standard.GetPropertyFlags(standard.FindPropertyIndex("_EmissionColor"));
            File.WriteAllText(args[Array.IndexOf(args, "-civbbOut") + 1],
                $"{{\n  \"unity\": \"{Application.unityVersion}\",\n  \"color_space\": \"{QualitySettings.activeColorSpace}\",\n" +
                $"  \"standard_hdr\": {((flags & ShaderPropertyFlags.HDR) != 0 ? "true" : "false")},\n  \"saved\": {N(Saved)},\n" +
                $"  \"keys\": {N(new Color(Keys['r'], Keys['g'], Keys['b'], Keys['a']))},\n" +
                $"  \"cases\": [\n{string.Join(",\n", cases)}\n  ]\n}}\n");
            Debug.Log($"CIVBB emission: {cases.Count} cases");
            code = 0;
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
        }
        AssetDatabase.DeleteAsset(Folder);
        PlayerSettings.colorSpace = space;
        EditorApplication.Exit(code);
    }
}
