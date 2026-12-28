//! Checks the steps behind Tools > CIVBB > Export avatar (ADR 0261) on the generated humanoid of `StandInCase`: an avatar
//! anywhere in the scene exports as one at the origin does and stays as it was, a selected bone finds it, and `civbb` compiles
//! the export.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEngine;
using UnityEngine.SceneManagement;

public static class ExportWindowCase
{
    /// The exporter's assembly is not referenced by default, so by reflection.
    static Type Exporter(string name) => Type.GetType($"Civbb.Exporter.{name}, Civbb.Exporter.Editor", true);

    static object Call(string method, params object[] args) => Exporter("AvatarExport").GetMethod(method).Invoke(null, args);

    static object Get(object of, string property) => of.GetType().GetProperty(property).GetValue(of);

    static void Check(bool ok, string what)
    {
        if (!ok)
        {
            throw new Exception($"not so: {what}");
        }
        Debug.Log($"CIVBB window: {what}");
    }

    static byte[] Write(GameObject avatar) =>
        (((byte[], string, List<(string, int)>))Call("Write", avatar)).Item1;

    static (int roots, int objects, Transform parent, Vector3 p, Quaternion q, Vector3 s, bool active) State(GameObject o) =>
        (SceneManager.GetActiveScene().rootCount, Resources.FindObjectsOfTypeAll<GameObject>().Length, o.transform.parent,
            o.transform.localPosition, o.transform.localRotation, o.transform.localScale, o.activeSelf);

    /// Entry point: `-executeMethod ExportWindowCase.Run -civbbExe <abs path of civbb>`.
    public static void Run()
    {
        int exit = 1;
        var folder = Path.GetFullPath(FileUtil.GetUniqueTempPathInProject() + " export window");
        try
        {
            var args = Environment.GetCommandLineArgs();
            var civbb = args[Array.IndexOf(args, "-civbbExe") + 1];
            Directory.CreateDirectory(folder);

            var avatar = StandInCase.Body(false);
            var (alone, _) = ((byte[], string))Exporter("Glb").GetMethod("Write")
                .Invoke(null, new object[] { avatar, new List<(string, string)>() });

            var stage = new GameObject("Stage").transform;
            stage.SetPositionAndRotation(new Vector3(3, 1, -2), Quaternion.Euler(0, 90, 0));
            stage.localScale = Vector3.one * 2;
            avatar.transform.SetParent(stage, false);
            avatar.transform.localPosition = new Vector3(1, 0, 2);
            avatar.SetActive(false);
            var before = State(avatar);
            Check(Write(avatar).SequenceEqual(alone), "an avatar under a turned parent exports as one alone at the origin");
            Check(State(avatar).Equals(before), "the scene is as before the export");

            // Bones and bind poses that don't match make the writer throw.
            var broken = new GameObject("Broken");
            broken.transform.SetParent(avatar.transform, false);
            var skin = broken.AddComponent<SkinnedMeshRenderer>();
            var mesh = new Mesh { vertices = new[] { Vector3.zero, Vector3.up, Vector3.right }, triangles = new[] { 0, 1, 2 } };
            mesh.boneWeights = Enumerable.Repeat(new BoneWeight { weight0 = 1 }, 3).ToArray();
            mesh.bindposes = new[] { Matrix4x4.identity };
            skin.sharedMesh = mesh;
            skin.bones = new[] { avatar.transform, broken.transform };
            before = State(avatar);
            bool threw = false;
            try
            {
                Write(avatar);
            }
            catch (System.Reflection.TargetInvocationException)
            {
                threw = true;
            }
            Check(threw, "a broken avatar does not export");
            Check(State(avatar).Equals(before), "the scene is as before the failed export");
            UnityEngine.Object.DestroyImmediate(broken);

            var bone = avatar.GetComponentsInChildren<Transform>(true).Last().gameObject;
            Check((GameObject)Call("Root", bone) == avatar, "a selected bone finds the avatar");
            var outfit = StandInCase.Body(false);
            outfit.transform.SetParent(bone.transform, false);
            Check((GameObject)Call("Root", outfit) == avatar, "an outfit with its own Animator finds the avatar");
            Check((GameObject)Call("Root", stage.gameObject) == null, "a parent of the avatar is no avatar");
            UnityEngine.Object.DestroyImmediate(outfit);

            var key = Path.Combine(folder, "keys", "signing.key");
            var package = Path.Combine(folder, "out put", "my avatar.civpkg");
            var glb = Path.Combine(folder, "avatar.glb");
            File.WriteAllBytes(glb, Write(avatar));
            (string error, object build) Compile()
            {
                var build = Call("Compile", civbb, key, glb, package, null);
                build.GetType().GetMethod("Wait").Invoke(build, null);
                return ((string)Get(build, "Error"), build);
            }
            var first = Compile();
            Check(first.error == null, $"civbb compiles the export {first.error}");
            var made = File.ReadAllBytes(key);
            Check(File.Exists(package), "the package is there");
            Check(((string)Get(first.build, "Markdown")).Length > 0, "the report is not empty");
            var second = Compile();
            Check(second.error == null && File.ReadAllBytes(key).SequenceEqual(made), "a second run keeps the key");
            File.WriteAllText(glb, "garbage");
            var failed = Compile().error;
            Check(failed != null && failed.Contains("civbb:"), $"a garbage GLB fails with civbb's words: {failed}");
            exit = 0;
        }
        catch (Exception e)
        {
            Debug.LogError($"CIVBB failed: {e}");
        }
        finally
        {
            if (Directory.Exists(folder))
            {
                Directory.Delete(folder, true);
            }
        }
        EditorApplication.Exit(exit);
    }
}
