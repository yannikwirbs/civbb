//! Checks that the world export takes a scene's UdonSharp scripts along (ADR 0292): the `world.json` it writes, the
//! module our compiler makes of it, `civbb` building the world, and what happens when a script does not compile. The
//! first scene's GLB, settings and module are the pipeline's fixtures.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;
using UnityEngine.Rendering;
using UnityEngine.SceneManagement;
using VRC.Udon;
using Object = UnityEngine.Object;

public static class WorldScriptsCase
{
    const string Folder = "Assets/CivbbScriptsCase";

    /// One line per script, in the hierarchy's order; an object's number is its node's plus one, and node 0 is the scene.
    const string Expected = "{\"scripts\":[\n" +
        "  {\"class\":\"Door\",\"object\":3,\"fields\":{\"speed\":2.5,\"turns\":-3,\"locked\":true," +
        "\"label\":\"say \\\"ä\\\"\",\"mark\":\"x\",\"way\":5,\"slide\":{\"x\":0.5,\"y\":0,\"z\":-2}," +
        "\"tint\":{\"r\":1,\"g\":0.5,\"b\":0,\"a\":1},\"hop\":{\"height\":1.5,\"times\":2},\"weight\":0.25," +
        "\"stops\":[0,1.5],\"parts\":[{\"object\":2},null],\"bell\":{\"script\":1},\"hinge\":{\"object\":2}," +
        "\"look\":{\"asset\":1},\"gone\":null,\"unseen\":{\"asset\":2},\"picture\":{\"asset\":3}," +
        "\"chime\":{\"asset\":4},\"spare\":{\"asset\":5},\"same\":{\"asset\":1},\"motion\":null,\"step\":0.5}},\n" +
        "  {\"class\":\"Bell\",\"object\":4,\"fields\":{\"rings\":7}},\n" +
        "  {\"class\":\"Bell\",\"object\":5,\"fields\":{\"rings\":0}}\n" +
        "]}\n";

    /// The GLB's `X_scripts`: the assets of the door's fields first, then what the objects have; the mesh that nothing
    /// shows is node 11, its plain material is 1, and the cube's mesh is the one on the door.
    const string Scene3d = "{\"assets\":[{\"material\":0},{\"mesh\":11},{\"texture\":0,\"srgb\":true},{\"clip\":1},{\"material\":2}," +
        "{\"mesh\":2},{\"clip\":0}],\"objects\":[" +
        "{\"node\":2,\"kinds\":13,\"values\":[[15,{\"asset\":0}],[16,{\"asset\":5}]]}," +
        "{\"node\":3,\"kinds\":13,\"values\":[[15,{\"asset\":0}],[16,{\"asset\":5}]]}," +
        "{\"node\":4,\"kinds\":13,\"values\":[[15,{\"asset\":0}],[16,{\"asset\":5}]]}," +
        "{\"node\":6,\"kinds\":397,\"values\":[[0,{\"number\":0}],[2,{\"number\":1}],[3,{\"number\":1}],[4,{\"number\":0.5}]," +
        "[5,{\"number\":2}],[6,{\"number\":1}],[13,{\"vector\":[0,1,0]}],[14,{\"vector\":[2,1,1]}],[15,{\"asset\":0}]," +
        "[16,{\"asset\":5}],[17,{\"asset\":6}]]}," +
        "{\"node\":7,\"kinds\":384}," +
        "{\"node\":8,\"kinds\":528,\"values\":[[7,{\"number\":1}],[8,{\"number\":2}],[9,{\"number\":2}],[10,{\"number\":2}]]}," +
        "{\"node\":9,\"kinds\":2048,\"values\":[[19,{\"number\":0}],[20,{\"number\":1}],[21,{\"text\":\"take\"}]," +
        "[22,{\"text\":\"press\"}]]}," +
        "{\"node\":10,\"kinds\":2048}" +
        "]}";

    static void Check(bool ok, string what)
    {
        if (!ok)
        {
            throw new Exception($"not so: {what}");
        }
        Debug.Log($"CIVBB world scripts: {what}");
    }

    static GameObject Cube(string name, Material material, Vector3 at)
    {
        var cube = GameObject.CreatePrimitive(PrimitiveType.Cube);
        cube.name = name;
        cube.transform.localPosition = at;
        cube.GetComponent<Renderer>().sharedMaterial = material;
        return cube;
    }

    /// Objects with components whose values are not the default, or all are.
    static void Components(Material material)
    {
        var things = Cube("Things", material, new Vector3(4, 0.5f, 2));
        things.GetComponent<Renderer>().enabled = false;
        var box = things.GetComponent<BoxCollider>();
        box.isTrigger = true;
        box.center = new Vector3(0, 1, 0);
        box.size = new Vector3(2, 1, 1);
        things.AddComponent<Rigidbody>().isKinematic = true;
        var source = things.AddComponent<AudioSource>();
        source.volume = 0.5f;
        source.pitch = 2;
        source.loop = true;
        source.clip = WorldExportCase.Clip(Folder);
        var plain = new GameObject("Plain");
        plain.AddComponent<Rigidbody>();
        plain.AddComponent<AudioSource>();
        var probe = new GameObject("Probe");
        probe.AddComponent<SphereCollider>().radius = 2;
        var reflection = probe.AddComponent<ReflectionProbe>();
        reflection.mode = ReflectionProbeMode.Realtime;
        reflection.refreshMode = ReflectionProbeRefreshMode.ViaScripting;
        reflection.timeSlicingMode = ReflectionProbeTimeSlicingMode.NoTimeSlicing;
        // one of the derived type with no value at its default, and one of the base type with a null text
        var remote = new GameObject("Remote").AddComponent<VRC.SDK3.Components.VRCPickup>();
        (remote.pickupable, remote.DisallowTheft) = (false, true);
        (remote.InteractionText, remote.UseText) = ("take", "press");
        new GameObject("Plain pickup").AddComponent<VRC.SDKBase.VRC_Pickup>().UseText = null;
    }

    /// Assets that nothing in the scene shows or plays, but the door's fields name.
    static void Assets(Door door)
    {
        var mesh = new Mesh { name = "Unseen mesh", vertices = new[] { Vector3.zero, Vector3.right, Vector3.up } };
        mesh.triangles = new[] { 0, 1, 2 };
        mesh.RecalculateNormals();
        AssetDatabase.CreateAsset(mesh, $"{Folder}/Unseen mesh.asset");
        var picture = new Texture2D(4, 4);
        File.WriteAllBytes($"{Folder}/picture.png", picture.EncodeToPNG());
        Object.DestroyImmediate(picture);
        AssetDatabase.ImportAsset($"{Folder}/picture.png");
        var motion = new AnimationClip();
        AssetDatabase.CreateAsset(motion, $"{Folder}/motion.anim");
        door.unseen = mesh;
        door.picture = AssetDatabase.LoadAssetAtPath<Texture2D>($"{Folder}/picture.png");
        door.chime = WorldExportCase.Clip(Folder, "chime");
        door.spare = new Material(Shader.Find("Standard")) { name = "Spare" };
        door.same = door.look as Material;
        door.motion = motion;
    }

    static Scene Save(Scene scene, string name)
    {
        Check(EditorSceneManager.SaveScene(scene, $"{Folder}/{name}.unity"), "the scene is saved");
        return scene;
    }

    static Scene Make()
    {
        var scene = EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
        var material = new Material(Shader.Find("Standard")) { name = "Red", color = Color.red };

        RenderSettings.skybox = null;
        var hinge = new GameObject("Hinge").transform;
        var door = Cube("Door", material, new Vector3(0, 0.5f, 2)).AddComponent<Door>();
        door.gameObject.AddComponent<UdonBehaviour>();
        var bell = Cube("Bell", material, new Vector3(2, 0.5f, 2)).AddComponent<Bell>();
        bell.rings = 7;
        Cube("Quiet bell", material, new Vector3(-2, 0.5f, 2)).AddComponent<Bell>().enabled = false;
        // no script of ours beside it: a graph, which is left out
        new GameObject("Graph").AddComponent<UdonBehaviour>();
        var gone = new GameObject("Editor only") { tag = "EditorOnly" }.transform;

        door.speed = 2.5f;
        door.turns = -3;
        door.locked = true;
        door.label = "say \"ä\"";
        door.mark = 'x';
        door.way = Way.Both;
        door.slide = new Vector3(0.5f, 0, -2);
        door.tint = new Color(1, 0.5f, 0, 1);
        door.hop = new Hop { height = 1.5f, times = 2 };
        var weight = new SerializedObject(door);
        weight.FindProperty("weight").floatValue = 0.25f;
        weight.ApplyModifiedPropertiesWithoutUndo();
        door.stops = new[] { 0, 1.5f };
        door.parts = new[] { hinge.gameObject, null };
        door.bell = bell;
        door.hinge = hinge;
        door.look = material;
        door.gone = gone;
        door.passed = 9;
        door.step = 0.5f;
        Assets(door);
        Components(material);
        return Save(scene, "Scripted world");
    }

    /// A scene with a script that does not compile.
    static Scene MakeBroken()
    {
        var scene = EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
        var material = new Material(Shader.Find("Standard")) { name = "Red", color = Color.red };
        RenderSettings.skybox = null;
        Cube("Broken", material, Vector3.zero).AddComponent<Broken>().spare =
            new Material(Shader.Find("Standard")) { name = "Spare" };
        new GameObject("Bell").AddComponent<Bell>();
        return Save(scene, "Broken world");
    }

    static (byte[] glb, string toml, byte[] module, string report, List<(string what, int count)> dropped) Export(
        Scene scene, string compiler)
    {
        var world = ((byte[] glb, string toml, byte[] module, string report, List<(string what, int count)> dropped))
            Type.GetType("Civbb.Exporter.WorldExport, Civbb.Exporter.Editor", true).GetMethod("Write")
                .Invoke(null, new object[] { scene, compiler });
        Debug.Log($"CIVBB world scripts: {world.report}");
        return world;
    }

    /// The GLB's JSON chunk.
    static string Chunk(byte[] glb) => System.Text.Encoding.UTF8.GetString(glb, 20, BitConverter.ToInt32(glb, 12)).TrimEnd();

    static string Nodes(string json)
    {
        int from = json.IndexOf("\"nodes\":[{", StringComparison.Ordinal);
        return json.Substring(from, json.IndexOf("],\"meshes\"", StringComparison.Ordinal) - from);
    }

    static string Left(List<(string what, int count)> dropped) =>
        string.Join("; ", dropped.Select(d => $"{d.what} {d.count}").OrderBy(d => d, StringComparer.Ordinal));

    /// The `world.json` the exporter writes for a scene, which it does not give out.
    static string Json(Scene scene)
    {
        var type = Type.GetType("Civbb.Exporter.ScriptExport, Civbb.Exporter.Editor", true);
        var exported = scene.GetRootGameObjects().SelectMany(o => o.GetComponentsInChildren<Transform>(true))
            .Where(t => !t.CompareTag("EditorOnly")).ToList();
        // node 0 is the scene's, the objects follow in the hierarchy's order
        Func<Transform, int> node = t => exported.IndexOf(t) < 0 ? -1 : exported.IndexOf(t) + 1;
        Action<string, int> skip = (what, count) => { };
        // assets are numbered as they are first named; an animation has no kind
        var named = new List<Object>();
        Func<Object, int> asset = o =>
        {
            if (o is AnimationClip)
            {
                return -1;
            }
            if (!named.Contains(o))
            {
                named.Add(o);
            }
            return named.IndexOf(o);
        };
        var scripts = type.GetMethod("Collect").Invoke(null, new object[] { exported, node, skip, asset });
        return (string)type.GetMethod("World", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)
            .Invoke(scripts, null);
    }

    /// Entry point: `-executeMethod WorldScriptsCase.Run -civbbExe <abs path of civbb>
    /// -civbbCompiler <abs path of script-compiler.dll> -civbbOut <abs dir>`.
    public static void Run()
    {
        int exit = 1;
        var folder = Path.GetFullPath(FileUtil.GetUniqueTempPathInProject() + " world scripts");
        var errors = new List<string>();
        void Heard(string message, string trace, LogType kind)
        {
            if (kind == LogType.Error)
            {
                errors.Add(message);
            }
        }
        try
        {
            var args = Environment.GetCommandLineArgs();
            string Argument(string name) => args[Array.IndexOf(args, name) + 1];
            var civbb = Argument("-civbbExe");
            var compiler = Argument("-civbbCompiler");
            var output = Argument("-civbbOut");
            Directory.CreateDirectory(folder);
            Directory.CreateDirectory(Folder);

            var scene = Make();
            var json = Json(scene);
            Check(json == Expected, $"world.json is as expected:\n{json}");
            var world = Export(scene, compiler);
            Check(!scene.isDirty, "the scene is as before the export");
            var left = Left(world.dropped);
            Check(left == "ReflectionProbe 1; Rigidbody 2; UdonBehaviour 1; collider without a mesh (does not block) 1; " +
                "mesh without a collider (blocks all the same) 1; script reference to an asset 1; script reference to an object that is not exported 1; " +
                "script that is off (runs all the same) 1", $"what is left out is counted: {left}");
            Check(world.module != null && world.module.Length > 8 && world.module[1] == 'a' && world.module[2] == 's',
                "the module is made");
            Check(world.toml == "name = \"Scripted world\"\nscripts = \"scripts.wasm\"\n", $"the settings name it: {world.toml}");

            var json3d = Chunk(world.glb);
            // the root extensions are the last, and X_scripts the last of them
            int at = json3d.IndexOf("\"X_scripts\":{", StringComparison.Ordinal);
            var scripts3d = json3d.Substring(at + 12, json3d.Length - at - 14);
            Check(at >= 0 && scripts3d == Scene3d, $"X_scripts is as expected:\n{scripts3d}");

            var without = Export(scene, null);
            Check(without.module == null && !without.toml.Contains("scripts")
                && Left(without.dropped).Contains("script (no compiler beside the civbb program) 3")
                && Left(without.dropped).Contains("VRCPickup 2")
                && !Chunk(without.glb).Contains("X_scripts"), "without a compiler scripts are left out");
            var nodes = Nodes(Chunk(without.glb)).Replace("\"children\":[1,2,3,4,5,6,7,8,9,10]", "\"children\":[1,2,3,4,5,6,7,8,9,10,11]") +
                ",{\"name\":\"Unseen mesh\",\"mesh\":4,\"extras\":{\"active\":false,\"hidden\":true}}";
            Check(Nodes(json3d) == nodes, $"the unseen mesh is on a node after all others:\n{Nodes(json3d)}");

            var broken = MakeBroken();
            Application.logMessageReceived += Heard;
            var other = Export(broken, compiler);
            Application.logMessageReceived -= Heard;
            Check(other.module == null && !other.toml.Contains("scripts"), "a script that does not compile leaves the world without any");
            var bare = Chunk(other.glb);
            Check(!bare.Contains("X_scripts") && !bare.Contains("Spare"), "and nothing that only its scripts named is in the GLB");
            var said = Left(other.dropped);
            Check(said == "script (not compiled: 3 errors, see the console) 2",
                $"and that is said: {said}");
            Check(errors.Count > 0 && errors.All(e => e.StartsWith("<a href=\"Assets/WorldScripts/Broken.cs\" line=\"", StringComparison.Ordinal)),
                $"each error has its file and line:\n{string.Join("\n", errors)}");

            var glb = Path.Combine(folder, "scripted.glb");
            var toml = Path.Combine(folder, "scripted.toml");
            var wasm = Path.Combine(folder, "scripts.wasm");
            File.WriteAllBytes(glb, world.glb);
            File.WriteAllText(toml, world.toml);
            File.WriteAllBytes(wasm, world.module);
            var exporter = Type.GetType("Civbb.Exporter.AvatarExport, Civbb.Exporter.Editor", true);
            var build = exporter.GetMethod("Compile").Invoke(null, new object[]
                { civbb, Path.Combine(folder, "signing.key"), glb, Path.Combine(folder, "scripted.civpkg"), toml });
            var error = (string)build.GetType().GetProperty("Error").GetValue(build);
            Check(error == null, $"civbb builds the world {error}");

            Directory.CreateDirectory(output);
            File.Copy(glb, Path.Combine(output, "scripted.glb"), true);
            File.Copy(toml, Path.Combine(output, "scripted.toml"), true);
            File.Copy(wasm, Path.Combine(output, "scripted.wasm"), true);
            exit = 0;
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
        }
        finally
        {
            Application.logMessageReceived -= Heard;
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
