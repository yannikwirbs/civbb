//! Checks the world export (ADR 0288) on a scene made here with everything it treats specially: it leaves the scene as it
//! was, counts what it leaves out, `civbb` compiles it, and the GLB and settings it wrote are the pipeline's fixtures.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;
using UnityEngine.SceneManagement;

public static class WorldExportCase
{
    const string Folder = "Assets/CivbbWorldCase";

    static void Check(bool ok, string what)
    {
        if (!ok)
        {
            throw new Exception($"not so: {what}");
        }
        Debug.Log($"CIVBB world: {what}");
    }

    static GameObject Cube(string name, Material material, Vector3 at, Transform parent = null)
    {
        var cube = GameObject.CreatePrimitive(PrimitiveType.Cube);
        cube.name = name;
        cube.transform.SetParent(parent, false);
        cube.transform.localPosition = at;
        cube.GetComponent<Renderer>().sharedMaterial = material;
        return cube;
    }

    static GameObject Empty(string name, Vector3 at, Transform parent = null)
    {
        var empty = new GameObject(name);
        empty.transform.SetParent(parent, false);
        empty.transform.localPosition = at;
        return empty;
    }

    /// A component of the exporter's runtime assembly, which this project does not reference.
    static Component Add(GameObject to, string type) =>
        to.AddComponent(Type.GetType($"Civbb.Exporter.{type}, Civbb.Exporter.StandIns", true));

    static void Set(Component on, string field, object value) => on.GetType().GetField(field).SetValue(on, value);

    /// A pyramid from a file imported with Read/Write off, as worlds' meshes mostly are.
    static Mesh Unreadable()
    {
        var path = $"{Folder}/pyramid.obj";
        File.WriteAllText(path, "o Pyramid\nv 0 1 0\nv -0.5 0 -0.5\nv 0.5 0 -0.5\nv 0 0 0.5\n" +
            "f 1 3 2\nf 1 4 3\nf 1 2 4\nf 2 3 4\n");
        AssetDatabase.ImportAsset(path);
        var importer = (ModelImporter)AssetImporter.GetAtPath(path);
        importer.isReadable = false;
        importer.SaveAndReimport();
        var mesh = AssetDatabase.LoadAllAssetsAtPath(path).OfType<Mesh>().First();
        Check(!mesh.isReadable, "the imported mesh has Read/Write off");
        return mesh;
    }

    /// A tenth of a second of a tone.
    public static AudioClip Clip(string folder = Folder, string name = "tone")
    {
        var path = $"{folder}/{name}.wav";
        using (var w = new BinaryWriter(File.Create(path)))
        {
            const int Rate = 8000, Samples = Rate / 10;
            w.Write("RIFF".ToCharArray());
            w.Write(36 + Samples * 2);
            w.Write("WAVEfmt ".ToCharArray());
            w.Write(16);
            w.Write((short)1);
            w.Write((short)1);
            w.Write(Rate);
            w.Write(Rate * 2);
            w.Write((short)2);
            w.Write((short)16);
            w.Write("data".ToCharArray());
            w.Write(Samples * 2);
            for (int i = 0; i < Samples; i++)
            {
                w.Write((short)(8000 * Math.Sin(i * 0.3)));
            }
        }
        AssetDatabase.ImportAsset(path);
        return AssetDatabase.LoadAssetAtPath<AudioClip>(path);
    }

    static Scene Make()
    {
        var scene = EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
        var material = new Material(Shader.Find("Standard")) { name = "Red", color = Color.red };
        RenderSettings.skybox = new Material(Shader.Find("Skybox/Procedural"));

        var ground = GameObject.CreatePrimitive(PrimitiveType.Plane);
        ground.name = "Ground";
        ground.GetComponent<Renderer>().sharedMaterial = material;
        var turned = Empty("Turned", new Vector3(1, 0, 2)).transform;
        turned.localRotation = Quaternion.Euler(0, 90, 0);
        turned.localScale = Vector3.one * 2;
        Cube("Below", material, new Vector3(1, 0.5f, 0), turned);
        Cube("Twin A", material, new Vector3(-3, 0.5f, 0));
        Cube("Twin B", material, new Vector3(-3, 0.5f, 2));
        Cube("Off", material, new Vector3(3, 0.5f, 0)).SetActive(false);
        Cube("Unseen", material, new Vector3(3, 0.5f, 2)).GetComponent<Renderer>().enabled = false;

        var levels = Empty("Levels", new Vector3(0, 0.5f, 5));
        var near = Cube("Near", material, Vector3.zero, levels.transform).GetComponent<Renderer>();
        var far = Cube("Far", material, Vector3.zero, levels.transform);
        UnityEngine.Object.DestroyImmediate(far.GetComponent<Collider>());
        levels.AddComponent<LODGroup>().SetLODs(new[]
        {
            new LOD(0.5f, new[] { near }),
            new LOD(0.1f, new[] { far.GetComponent<Renderer>() }),
        });

        Empty("Wall", new Vector3(5, 1, 0)).AddComponent<BoxCollider>();
        var pyramid = Empty("Pyramid", new Vector3(-5, 0, 0));
        pyramid.AddComponent<MeshFilter>().sharedMesh = Unreadable();
        pyramid.AddComponent<MeshRenderer>().sharedMaterial = material;
        Cube("Editor only", material, new Vector3(0, 5, 0)).tag = "EditorOnly";

        var chair = Empty("Chair", new Vector3(0, 0, -3));
        var seat = Add(chair, "StandIns.VRCStation");
        Set(seat, "stationExitPlayerLocation", Empty("Chair exit", new Vector3(0, 0, 1), chair.transform).transform);
        Set(Add(Empty("Bench", new Vector3(2, 0, -3)), "StandIns.VRCStation"), "seated", false);
        ((Behaviour)Add(Empty("Stool", new Vector3(4, 0, -3)), "StandIns.VRCStation")).enabled = false;

        var descriptor = Empty("Descriptor", Vector3.zero);
        var start = Empty("Start", new Vector3(4, 0, 4), descriptor.transform);
        Set(Add(descriptor, "StandIns.VRCSceneDescriptor"), "spawns", new[] { null, start.transform, descriptor.transform });

        var rules = Add(Empty("Rules", Vector3.zero), "WorldRules");
        Set(rules, "flight", true);
        Set(rules, "limitEyeHeight", true);
        Set(rules, "minEyeHeight", 0.5f);
        Set(rules, "maxEyeHeight", 2f);

        var radio = Empty("Radio", new Vector3(0, 1, 3)).AddComponent<AudioSource>();
        radio.clip = Clip();
        radio.loop = true;
        Empty("Lamp", new Vector3(0, 3, 0)).AddComponent<Light>();
        Check(EditorSceneManager.SaveScene(scene, $"{Folder}/Test world.unity"), "the scene is saved");
        return scene;
    }

    /// Entry point: `-executeMethod WorldExportCase.Run -civbbExe <abs path of civbb> -civbbOut <abs dir>`.
    public static void Run()
    {
        int exit = 1;
        var folder = Path.GetFullPath(FileUtil.GetUniqueTempPathInProject() + " world export");
        try
        {
            var args = Environment.GetCommandLineArgs();
            var civbb = args[Array.IndexOf(args, "-civbbExe") + 1];
            var output = args[Array.IndexOf(args, "-civbbOut") + 1];
            Directory.CreateDirectory(folder);
            Directory.CreateDirectory(Folder);

            var scene = Make();
            int Objects() => Resources.FindObjectsOfTypeAll<GameObject>().Length;
            var before = (scene.isDirty, Objects());
            var world = ((byte[] glb, string toml, byte[] module, string report, List<(string what, int count)> dropped))
                Type.GetType("Civbb.Exporter.WorldExport, Civbb.Exporter.Editor", true).GetMethod("Write")
                    .Invoke(null, new object[] { scene, null });
            Debug.Log($"CIVBB world: {world.report}");
            Check(!before.isDirty && (scene.isDirty, Objects()) == before, "the scene is as before the export");

            var left = string.Join("; ", world.dropped.Select(d => $"{d.what} {d.count}").OrderBy(d => d, StringComparer.Ordinal));
            const string Expected = "Light 1; VRCStation (off or inactive) 1; collider without a mesh (does not block) 1; further spawn point 1; " +
                "mesh of a lower LOD level 1; mesh without a collider (blocks all the same) 1; skybox 1";
            Check(left == Expected, $"what is left out is counted: {left}");

            var glb = Path.Combine(folder, "world.glb");
            var toml = Path.Combine(folder, "world.toml");
            File.WriteAllBytes(glb, world.glb);
            File.WriteAllText(toml, world.toml);
            var exporter = Type.GetType("Civbb.Exporter.AvatarExport, Civbb.Exporter.Editor", true);
            var build = exporter.GetMethod("Compile").Invoke(null, new object[]
                { civbb, Path.Combine(folder, "signing.key"), glb, Path.Combine(folder, "world.civpkg"), toml });
            var error = (string)build.GetType().GetProperty("Error").GetValue(build);
            Check(error == null, $"civbb compiles the world {error}");

            Directory.CreateDirectory(output);
            File.Copy(glb, Path.Combine(output, "world.glb"), true);
            File.Copy(toml, Path.Combine(output, "world.toml"), true);
            exit = 0;
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
        }
        finally
        {
            EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
            AssetDatabase.DeleteAsset(Folder);
            if (Directory.Exists(folder))
            {
                Directory.Delete(folder, true);
            }
        }
        EditorApplication.Exit(exit);
    }
}
