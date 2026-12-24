// Records how Unity draws meshes below mirrored and unevenly scaled transforms (#253, ADR 0189): the world matrix, the
// normal and tangent a shader gets, the side of the triangles seen and the sign for bitangents, for rigid and skinned
// renderers. `tools/unity-batch.sh --graphics tools/unity-truth Scales.Record -civbbOut <abs json>`.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEngine;
using Object = UnityEngine.Object;

public static class Scales
{
    // The mesh's one normal and tangent; its quad faces -Z.
    static readonly Vector3 Normal = new Vector3(0.48f, 0.36f, -0.8f);
    static readonly Vector4 Tangent = new Vector4(0.8f, 0.6f, 0, 1);
    static Camera camera;
    static Material material;

    static string N(params float[] v) =>
        "[" + string.Join(", ", v.Select(x => x.ToString("R", CultureInfo.InvariantCulture))) + "]";

    static Mesh Quad(bool skinned)
    {
        var m = new Mesh
        {
            vertices = new[] { new Vector3(-1, -1, 0), new Vector3(-1, 1, 0), new Vector3(1, 1, 0), new Vector3(1, -1, 0) },
            normals = Enumerable.Repeat(Normal, 4).ToArray(),
            tangents = Enumerable.Repeat(Tangent, 4).ToArray(),
            triangles = new[] { 0, 1, 2, 0, 2, 3 },
        };
        if (skinned)
        {
            m.boneWeights = Enumerable.Repeat(new BoneWeight { boneIndex0 = 0, weight0 = 1 }, 4).ToArray();
            m.bindposes = new[] { Matrix4x4.identity };
        }
        return m;
    }

    static Color Shot(float mode)
    {
        material.SetFloat("_Mode", mode);
        camera.Render();
        RenderTexture.active = camera.targetTexture;
        var image = new Texture2D(32, 32, TextureFormat.RGBAFloat, false);
        image.ReadPixels(new Rect(0, 0, 32, 32), 0, 0);
        return image.GetPixel(16, 16);
    }

    // `outer` holds `inner`; the mesh hangs from `inner`, or is skinned to it with its renderer on a node scaled by
    // `renderer`, and `root` makes `inner` the root bone.
    static string Case(string name, Vector3 outer, Vector3 inner, Vector3? renderer = null, bool root = false)
    {
        var a = new GameObject("outer").transform;
        var b = new GameObject("inner").transform;
        b.SetParent(a, false);
        (a.localPosition, a.localEulerAngles, a.localScale) = (new Vector3(0.3f, -0.2f, 0.5f), new Vector3(20, -35, 50), outer);
        (b.localPosition, b.localEulerAngles, b.localScale) = (new Vector3(0.1f, 0.4f, -0.3f), new Vector3(-40, 25, 15), inner);
        var shown = b.gameObject;
        if (renderer is Vector3 r)
        {
            shown = new GameObject("shown");
            shown.transform.localScale = r;
            var s = shown.AddComponent<SkinnedMeshRenderer>();
            (s.sharedMesh, s.sharedMaterial, s.bones, s.updateWhenOffscreen) = (Quad(true), material, new[] { b }, true);
            s.rootBone = root ? b : null;
        }
        else
        {
            shown.AddComponent<MeshFilter>().sharedMesh = Quad(false);
            shown.AddComponent<MeshRenderer>().sharedMaterial = material;
        }
        var m = b.localToWorldMatrix;
        // Before the side the triangles face by their order.
        var facing = Vector3.Cross(m.MultiplyVector(new Vector3(0, 2, 0)), m.MultiplyVector(new Vector3(2, 2, 0))).normalized;
        var centre = (Vector3)m.GetColumn(3);
        camera.transform.position = centre + facing * 5;
        camera.transform.rotation = Quaternion.LookRotation(-facing);
        Color n = Shot(0), t = Shot(1);
        if (n.a == 0) throw new InvalidOperationException($"{name}: nothing in front of the camera");
        string Node(Transform x) =>
            $"{{\"translation\": {N(x.localPosition.x, x.localPosition.y, x.localPosition.z)}, " +
            $"\"rotation\": {N(x.localRotation.x, x.localRotation.y, x.localRotation.z, x.localRotation.w)}, " +
            $"\"scale\": {N(x.localScale.x, x.localScale.y, x.localScale.z)}}}";
        var skin = renderer is Vector3 q ? $"{{\"renderer\": {N(q.x, q.y, q.z)}, \"root\": {(root ? "true" : "false")}}}" : "null";
        var line = $"    {{\"name\": \"{name}\", \"nodes\": [{Node(a)}, {Node(b)}], \"skin\": {skin},\n" +
            $"     \"world\": {N(Enumerable.Range(0, 16).Select(i => m[i]).ToArray())},\n" +
            $"     \"normal\": {N(n.r, n.g, n.b)}, \"tangent\": {N(t.r, t.g, t.b)}, \"front\": {N(n.a)[1..^1]}, \"handedness\": {N(t.a)[1..^1]}}}";
        Object.DestroyImmediate(a.gameObject);
        if (shown != null) Object.DestroyImmediate(shown);
        return line;
    }

    public static void Record()
    {
        try
        {
            var args = Environment.GetCommandLineArgs();
            camera = new GameObject("camera").AddComponent<Camera>();
            camera.targetTexture = new RenderTexture(32, 32, 24, RenderTextureFormat.ARGBFloat);
            (camera.orthographic, camera.orthographicSize) = (true, 0.05f);
            (camera.clearFlags, camera.backgroundColor) = (CameraClearFlags.SolidColor, Color.clear);
            material = new Material(Shader.Find("Hidden/CIVBB/Scales"));
            Vector3 one = Vector3.one, mirrored = new Vector3(-1, 1, 1), uneven = new Vector3(1, 0.4f, 1.5f);
            var cases = new List<string>
            {
                Case("plain", one, one),
                Case("even", one * 2, one * 0.3f),
                Case("mirrored in x", one, mirrored),
                Case("mirrored in z", one, new Vector3(1, 1, -1)),
                Case("mirrored in all", one, -one),
                Case("below a mirrored node", mirrored, one),
                Case("mirrored twice", mirrored, mirrored),
                Case("uneven", one, uneven),
                Case("sheared", uneven, one),
                Case("sheared and uneven", uneven, new Vector3(2, 0.7f, 1)),
                Case("mirrored and sheared", new Vector3(-1, 0.5f, 1), uneven),
                Case("skinned", one, one, one),
                Case("skinned with an uneven renderer", one, one, uneven),
                Case("skinned to a sheared bone", uneven, uneven, one),
                Case("skinned to a mirrored bone", mirrored, uneven, one),
                Case("skinned to a mirrored root bone", mirrored, uneven, one, true),
                Case("skinned with a mirrored renderer", one, uneven, mirrored),
                Case("skinned with a mirrored renderer and a root bone", one, uneven, mirrored, true),
            };
            File.WriteAllText(args[Array.IndexOf(args, "-civbbOut") + 1],
                $"{{\n  \"unity\": \"{Application.unityVersion}\",\n  \"mesh_normal\": {N(Normal.x, Normal.y, Normal.z)},\n" +
                $"  \"mesh_tangent\": {N(Tangent.x, Tangent.y, Tangent.z, Tangent.w)},\n" +
                $"  \"cases\": [\n{string.Join(",\n", cases)}\n  ]\n}}\n");
            Debug.Log($"CIVBB scales: {cases.Count} cases");
            EditorApplication.Exit(0);
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
            EditorApplication.Exit(1);
        }
    }
}
