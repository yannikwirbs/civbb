// What ends an actor, what is refused and how, and that the output depends on nothing but the input.
using System.Text.RegularExpressions;
using Xunit;

namespace Civbb.ScriptCompiler.Tests;

public class CompilerTests
{
    const string Usings = "using UnityEngine; using UdonSharp; using System;\n";
    const string World = "{\"scripts\":[{\"class\":\"A\",\"object\":1}]}";

    static Output Compile(string source, string world = World) => Compiler.Compile(new[] { ("A.cs", source) }, "world.json", world);
    static string Class(string members) => Usings + "public class A : UdonSharpBehaviour\n{\n" + members + "\n}\n";

    static ModuleRun Run(string members)
    {
        var o = Compile(Class(members));
        Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
        return new ModuleRun(o.Wasm);
    }

    [Fact]
    public void the_script_hosts_module_is_this_compilers()
    {
        var o = Compiler.Compile(new[] { ("Spinner.cs", File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "scripts", "Spinner.cs"))) },
            "world.json", "{\"scripts\":[{\"class\":\"Spinner\",\"object\":1,\"fields\":{\"speed\":1.0}}]}");
        Assert.Empty(o.Errors);
        if (Environment.GetEnvironmentVariable("CIVBB_BLESS") == "1")
            File.WriteAllBytes(Path.Combine(AppContext.BaseDirectory, "../../../../../../crates/script-host/tests/data/spinner.wasm"), o.Wasm);
        else
            Assert.True(o.Wasm.SequenceEqual(File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "spinner.wasm"))), "see README.md");
    }

    [Fact]
    public void a_module_without_delayed_events_has_no_queue()
    {
        using var without = Run("void Start() { SendCustomEvent(\"Hit\"); }");
        using var with = Run("void Start() { SendCustomEventDelayedFrames(\"Hit\", 1); }");
        Assert.Equal(2, without.Memory.ReadInt32(12)); // the roots: the script, the statics, and the queue
        Assert.Equal(3, with.Memory.ReadInt32(12));
    }

    [Fact]
    public void too_many_delayed_events_are_dropped_and_said_once()
    {
        using var m = Run("int n; public void Hit() { n++; }\nvoid Start() { for (int i = 0; i < 5000; i++) SendCustomEventDelayedFrames(\"Hit\", 1); }\n"
            + "void Update() { Debug.Log(n); }");
        m.Start();
        m.Update();
        m.Update();
        Assert.Equal(new[] { "too many delayed events", "4096", "4096" }, m.Scene.Logs);
    }

    [Fact]
    public void one_that_keeps_everything_ends_at_the_limit()
    {
        using var m = Run("int[][] kept = new int[100000][]; int n; void Update() { kept[n++] = new int[1000]; }");
        m.Start();
        int frames = 0;
        Assert.ThrowsAny<Wasmtime.WasmtimeException>(() => { for (; frames < 100000; frames++) m.Update(); });
        Assert.Equal("out of memory", m.Scene.Logs[^1]);
        Assert.True(m.Memory.GetLength() <= 16 << 20);
        Assert.InRange(frames, 1300, 4200); // collecting needs room for a copy: a third of the memory can be kept for sure

        using var once = Run("int[] a; void Start() { a = new int[5000000]; }");
        Assert.ThrowsAny<Wasmtime.WasmtimeException>(once.Start);
        Assert.Equal("array too large", once.Scene.Logs[^1]);
    }

    [Theory]
    [InlineData("int i = 3; int j = i switch { 1 => 2 };", "no arm matches")]
    [InlineData("int[] a; a = null; a[0] = 1;", "null reference")]
    [InlineData("int[] a = new int[2]; int i = -1; a[i]++;", "index out of range")]
    [InlineData("int[] a = new int[2]; long i = 1L << 32; a[i] = 3;", "index out of range")]
    [InlineData("string s = \"abc\"; int i = 3; char c = s[i];", "index out of range")]
    [InlineData("string s = null; int i = s.Length;", "null reference")]
    [InlineData("int z = 0; int i = 1 / z;", "division by zero")]
    [InlineData("ulong z = 0; z %= z;", "division by zero")]
    [InlineData("other.n = 1;", "null reference")]
    [InlineData("other.Start();", "null reference")]
    [InlineData("Transform t = null; t.position = Vector3.one;", "null reference")]
    [InlineData("GameObject g = null; Transform t = g.transform;", "null reference")]
    [InlineData("Transform t = null; A a = t.GetComponent<A>();", "null reference")]
    [InlineData("MeshRenderer r = null; r.enabled = true;", "null reference")]
    [InlineData("string s = null; bool b = s.Equals(\"a\");", "null reference")]
    [InlineData("byte[] d = null; string s = Convert.ToBase64String(d);", "null reference")]
    [InlineData("byte[] d = Convert.FromBase64String(null);", "null reference")]
    [InlineData("byte[] d = Convert.FromBase64String(\"QUJ\");", "not base64")]
    [InlineData("byte[] d = Convert.FromBase64String(\"QU=J\");", "not base64")]
    [InlineData("byte[] d = Convert.FromBase64String(\"Q===\");", "not base64")]
    [InlineData("byte[] d = Convert.FromBase64String(\"QU!=\");", "not base64")]
    [InlineData("byte[] d = Convert.FromBase64String(\"QUJD\\f\");", "not base64")]
    [InlineData("Material m = GetComponent<Renderer>() == null ? null : null; m.SetFloat(\"_X\", 1f);", "null reference")]
    public void a_failure_says_where(string code, string what)
    {
        using var m = Run("public A other; public int n;\npublic void Start() {\n" + code + "\nDebug.Log(\"after\"); }");
        Assert.ThrowsAny<Wasmtime.WasmtimeException>(m.Start);
        Assert.Equal(new[] { "A.cs:6: " + what }, m.Scene.Logs);
    }

    [Fact]
    public void a_bad_cast_says_where()
    {
        var o = Compile(Class("void Start() {\nUdonSharpBehaviour u = this;\nB b = (B)u;\nDebug.Log(\"after\"); }") + "public class B : UdonSharpBehaviour { }\n");
        Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
        using var m = new ModuleRun(o.Wasm);
        Assert.ThrowsAny<Wasmtime.WasmtimeException>(m.Start);
        Assert.Equal(new[] { "A.cs:6: invalid cast" }, m.Scene.Logs);
    }

    // Objects 2 (mesh renderer and filter), 3 (skinned) and 5 (audio source) of the test scene, and one asset of each kind.
    const string EngineFields = "public Renderer plain, skin; public Component part; public UnityEngine.Object material, mesh, texture, clip, thing; public Renderer none;";
    const string EngineWorld = "{\"scripts\":[{\"class\":\"A\",\"object\":1,\"fields\":{\"plain\":{\"object\":2},\"skin\":{\"object\":3},\"part\":{\"object\":5},"
        + "\"material\":{\"asset\":1},\"mesh\":{\"asset\":2},\"texture\":{\"asset\":3},\"clip\":{\"asset\":4},\"thing\":{\"object\":2}}}]}";

    static ModuleRun RunEngine(string code)
    {
        var o = Compile(Class(EngineFields + "\nvoid Start() {\n" + code + "\nDebug.Log(\"after\"); }"), EngineWorld);
        Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
        return new ModuleRun(o.Wasm);
    }

    [Theory]
    [InlineData("var x = (SkinnedMeshRenderer)plain;")]
    [InlineData("var x = (MeshRenderer)skin;")]
    [InlineData("var x = (AudioSource)(Component)plain;")]
    [InlineData("var x = (Mesh)material;")]
    [InlineData("var x = (Renderer)material;")]
    [InlineData("var x = (Transform)material;")]
    [InlineData("var x = (GameObject)clip;")]
    [InlineData("var x = (Material)thing;")]
    [InlineData("var x = (Texture2D)thing;")]
    [InlineData("var x = (AudioClip)texture;")]
    [InlineData("foreach (Mesh x in new UnityEngine.Object[] { mesh, material }) { }")]
    public void a_bad_cast_of_an_engine_type_says_where(string code)
    {
        using var m = RunEngine(code);
        Assert.ThrowsAny<Wasmtime.WasmtimeException>(m.Start);
        Assert.Equal(new[] { "A.cs:6: invalid cast" }, m.Scene.Logs);
    }

    [Fact]
    public void a_good_cast_of_an_engine_type_passes()
    {
        using var m = RunEngine("var a = (MeshRenderer)plain; var b = (SkinnedMeshRenderer)skin; var c = (AudioSource)part; var d = (Renderer)(UnityEngine.Object)plain; "
            + "var e = (Material)material; var f = (Mesh)mesh; var g = (Texture)texture; var h = (Texture2D)g; var i = (AudioClip)clip; "
            + "var j = (GameObject)thing; var k = (Transform)thing; var l = (Component)thing; "
            + "Debug.Log((SkinnedMeshRenderer)none == null); Debug.Log((Material)(UnityEngine.Object)none == null); Debug.Log((Transform)(UnityEngine.Object)none == null); "
            + "UnityEngine.Object up = a; up = h; Component u = b; Debug.Log(a != null && f != null && h != null && i != null && k != null);");
        m.Start();
        Assert.Equal(new[] { "True", "True", "True", "True", "after" }, m.Scene.Logs);
    }

    [Fact]
    public void as_and_is_tell_engine_types_apart()
    {
        using var m = RunEngine("Debug.Log(plain is MeshRenderer); Debug.Log(plain is SkinnedMeshRenderer); Debug.Log(plain is not SkinnedMeshRenderer);\n"
            + "Debug.Log(plain as SkinnedMeshRenderer == null); Debug.Log(skin as SkinnedMeshRenderer == skin); Debug.Log(none is Renderer); Debug.Log(none is SkinnedMeshRenderer);\n"
            + "Debug.Log(plain is Renderer); Debug.Log(skin is Component); Debug.Log(material is Material); Debug.Log(material is Mesh); Debug.Log(material is Component);\n"
            + "Debug.Log(thing is Material); Debug.Log(thing is Transform); Debug.Log(texture is Texture2D);\n"
            + "if (skin is SkinnedMeshRenderer s) Debug.Log(s == skin); Debug.Log(part is AudioSource x && x != null);\n"
            + "foreach (var o in new UnityEngine.Object[] { null, plain, material, mesh, clip })\n"
            + "switch (o) { case Material: Debug.Log(\"material\"); break; case Mesh q: Debug.Log(q == mesh); break; case MeshFilter: Debug.Log(\"filter\"); break; default: Debug.Log(\"other\"); break; }\n"
            + "Debug.Log(material switch { AudioClip => 1, Texture => 2, Material => 3, _ => 4 } == 3);");
        m.Start();
        Assert.Equal(("True False True " + "True True False False " + "True True True False False " + "False True True " + "True True "
            + "other filter material True other True after").Split(' '), m.Scene.Logs);
    }

    [Fact]
    public void a_script_is_valid_while_it_is_not_null()
    {
        const string world = "{\"scripts\":[{\"class\":\"A\",\"object\":1,\"fields\":{\"other\":{\"script\":1}}},{\"class\":\"B\",\"object\":2}]}";
        var o = Compile(Class("public B other, none; void Start() { var u = VRC.SDKBase.Utilities.IsValid(this); Debug.Log(u);\n"
            + "Debug.Log(VRC.SDKBase.Utilities.IsValid(other)); Debug.Log(VRC.SDKBase.Utilities.IsValid(none)); }") + "public class B : UdonSharpBehaviour { }\n", world);
        Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
        using var m = new ModuleRun(o.Wasm);
        m.Start();
        Assert.Equal(new[] { "True", "True", "False" }, m.Scene.Logs);
    }

    [Theory]
    [InlineData("object o = 1L; int i = (int)o;")]
    [InlineData("object o = null; int i = (int)o;")]
    [InlineData("object o = \"no\"; int i = (int)o;")]
    [InlineData("object o = new int[1]; float[] x = (float[])o;")]
    [InlineData("object o = this; string s = (string)o;")]
    [InlineData("object o = 1; A a = (A)o;")]
    [InlineData("object o = transform; GameObject g = (GameObject)o;")]
    [InlineData("object o = E.One; int i = (int)o;")]
    public void a_wrong_unboxing_says_where(string code)
    {
        var o = Compile(Class("void Start() {\n\n" + code + "\nDebug.Log(\"after\"); }") + "public enum E { One }\n");
        Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
        using var m = new ModuleRun(o.Wasm);
        Assert.ThrowsAny<Wasmtime.WasmtimeException>(m.Start);
        Assert.Equal(new[] { "A.cs:6: invalid cast" }, m.Scene.Logs);
    }

    [Fact]
    public void an_array_of_impossible_length_ends_the_actor()
    {
        foreach (var length in new[] { "int n = -1;", "long n = 1L << 32;", "uint n = 4000000000;" })
        {
            using var m = Run("void Start() { " + length + " int[] a = new int[n]; }");
            Assert.ThrowsAny<Wasmtime.WasmtimeException>(m.Start);
            Assert.Equal(new[] { "array too large" }, m.Scene.Logs);
        }
    }

    // The host gives an update 4,000,000 fuel and ends a world's scripts that take more.
    [Fact]
    public void ignoring_case_leaves_an_update_most_of_its_fuel()
    {
        using var m = Run("string s = \"\";\nvoid Start() { for (int i = 0; i < 1000; i++) s += (char)(0x410 + i % 64); }\n"
            + "void Update() { Debug.Log(s.IndexOf(\"\\u0473\", StringComparison.OrdinalIgnoreCase)); }");
        m.Start();
        m.Budget = 1_500_000;
        m.Update();
        Assert.Equal(new[] { "-1" }, m.Scene.Logs);
    }

    // The handles in such an array are no addresses, also where one is a number inside the heap.
    [Fact]
    public void the_collector_leaves_the_handles_in_a_new_array_of_scripts_alone()
    {
        var o = Compile(Class("Component[] kept = new UdonSharpBehaviour[1];\nint frame;\n"
            + "void Start() { kept[0] = transform; }\n"
            + "void Update() { int[] garbage = new int[100000]; Debug.Log(++frame + \" \" + (kept[0] == transform) + garbage.Length); }"),
            "{\"scripts\":[{\"class\":\"A\",\"object\":100000}]}");
        Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
        using var m = new ModuleRun(o.Wasm);
        m.Scene.Place(100000);
        m.Start();
        for (int i = 0; i < 3; i++) m.Update();
        Assert.Equal(new[] { "1 True100000", "2 True100000", "3 True100000" }, m.Scene.Logs);
    }

    // What .NET throws in a function of string or of Array.
    [Theory]
    [InlineData("s.Substring(4);", "string: index out of range")]
    [InlineData("s.Substring(-1);", "string: index out of range")]
    [InlineData("s.Substring(1, 3);", "string: index out of range")]
    [InlineData("s.IndexOf('a', 4);", "string: index out of range")]
    [InlineData("s.IndexOf(\"a\", -1);", "string: index out of range")]
    [InlineData("s.Remove(4);", "string: index out of range")]
    [InlineData("s.Remove(2, 2);", "string: index out of range")]
    [InlineData("s.Insert(4, \"\");", "string: index out of range")]
    [InlineData("s.Contains(none);", "string: null reference")]
    [InlineData("s.IndexOf(none);", "string: null reference")]
    [InlineData("s.StartsWith(none);", "string: null reference")]
    [InlineData("s.Insert(0, none);", "string: null reference")]
    [InlineData("s.Replace(none, s);", "string: null reference")]
    [InlineData("s.StartsWith(none, StringComparison.Ordinal);", "string: null reference")]
    [InlineData("s.IndexOf(\"a\", 2, 2, StringComparison.Ordinal);", "string: index out of range")]
    [InlineData("s.LastIndexOf('a', 3);", "string: index out of range")]
    [InlineData("s.Contains(\"a\", (StringComparison)6);", "string: unknown comparison")]
    [InlineData("s.Replace(\"\", s);", "string.Replace: empty old value")]
    [InlineData("string.Join(s, (string[])null);", "string.Join: null reference")]
    [InlineData("none.Trim();", "A.cs:6: null reference")]
    [InlineData("Array.Copy(a, b, 4);", "A.cs:6: index out of range")]
    [InlineData("Array.Copy(a, b, -1);", "A.cs:6: index out of range")]
    [InlineData("Array.Copy(a, 2, b, 0, 2);", "A.cs:6: index out of range")]
    [InlineData("Array.Copy(a, 0, b, 2, 2);", "A.cs:6: index out of range")]
    [InlineData("Array.Copy(a, -1, b, 0, 1);", "A.cs:6: index out of range")]
    [InlineData("Array.Copy(a, 0, b, int.MaxValue, 1);", "A.cs:6: index out of range")]
    [InlineData("Array.Copy(a, gone, 0);", "A.cs:6: null reference")]
    [InlineData("a.CopyTo(b, 1);", "A.cs:6: index out of range")]
    [InlineData("a.CopyTo(gone, 0);", "A.cs:6: null reference")]
    [InlineData("gone.CopyTo(a, 0);", "A.cs:6: null reference")]
    [InlineData("Array.IndexOf(a, 1, 4);", "Array.IndexOf: index out of range")]
    [InlineData("Array.IndexOf(a, 1, 1, 3);", "Array.IndexOf: index out of range")]
    [InlineData("Array.IndexOf(a, 1, -1);", "Array.IndexOf: index out of range")]
    [InlineData("Array.IndexOf(gone, 1);", "A.cs:6: null reference")]
    public void a_function_that_cannot_do_it_ends_the_actor(string code, string what)
    {
        using var m = Run("int[] a = new int[3], b = new int[3], gone; string s = \"abc\", none;\npublic void Start() {\n" + code + "\nDebug.Log(\"after\"); }");
        Assert.ThrowsAny<Wasmtime.WasmtimeException>(m.Start);
        Assert.Equal(new[] { what }, m.Scene.Logs);
    }

    // The compiler of C# says it: a member of VRChat that isn't built is not declared.
    [Fact]
    public void a_member_of_a_player_that_is_not_built_is_an_error_with_a_place()
    {
        var got = Compile(Class("void Start() {\nVRC.SDKBase.VRCPlayerApi p = null;\np.TeleportTo(Vector3.zero, Quaternion.identity);\np.SetPlayerTag(\"a\", \"b\"); }")).Errors;
        Assert.Equal(2, got.Count);
        Assert.Matches(@"^A\.cs\(\d+,3\): error: CS1061: .*TeleportTo", got[0]);
        Assert.Matches(@"^A\.cs\(\d+,3\): error: CS1061: .*SetPlayerTag", got[1]);
    }

    // In Refused.txt ` marks where an error is expected, and the comment at the end of the line says which, in order.
    [Fact]
    public void what_is_not_supported_is_an_error_with_a_place()
    {
        var want = new List<string>();
        var source = new List<string>();
        foreach (var line in File.ReadAllLines(Path.Combine(AppContext.BaseDirectory, "scripts", "Refused.txt")))
        {
            var parts = line.Split("//! ");
            var code = parts[0];
            foreach (var what in parts.Length > 1 ? parts[1].Split(" | ") : Array.Empty<string>())
            {
                int at = code.IndexOf('`');
                Assert.True(at >= 0, "no mark: " + line);
                code = code.Remove(at, 1);
                want.Add($"A.cs({source.Count + 1},{at + 1}): error: not supported: {what}");
            }
            source.Add(code);
        }
        var got = Compile(string.Join("\n", source)).Errors;
        Assert.True(want.Count > 45);
        Assert.True(want.SequenceEqual(got), "missing:\n" + string.Join("\n", want.Except(got)) + "\nunexpected:\n" + string.Join("\n", got.Except(want)) + "\nor in another order");
    }

    [Fact]
    public void errors_are_in_the_order_of_their_places()
    {
        // an error of C# itself, one found by the check, both of one run
        var o = Compile(Class("int a = 1.5f.GetHashCode();\nvoid Start() { int b = \"x\"; }\nvoid F() { lock (this) { } }"));
        Assert.Null(o.Wasm);
        Assert.Equal(new[] { 4, 5, 6 }, o.Errors.Select(e => int.Parse(Regex.Match(e, @"^A\.cs\((\d+),\d+\): error: ").Groups[1].Value)).ToArray());
        // found only while emitting: an initialiser does not hide a method's
        o = Compile(Class("void Start() { _ = 3; }\nint a = 2, b = Math.Max(1, 2);\nvoid F() { _ = 4; }"));
        Assert.Null(o.Wasm);
        Assert.True(o.Errors.Count >= 1, string.Join("\n", o.Errors));
        o = Compile(Class("void Start() { _ = 3; }\nint a;\nvoid F() { _ = 4; }"));
        Assert.Equal(new[] { "A.cs(4,16)", "A.cs(6,12)" }, o.Errors.Select(e => e[..e.IndexOf(':')]).ToArray());
    }

    [Fact]
    public void errors_of_the_world_name_the_field()
    {
        var source = Class("public int n; int hidden; public Transform t; public A other; public byte b;");
        string One(string fields) => string.Join("\n", Compile(source, "{\"scripts\":[{\"class\":\"A\",\"object\":1,\"fields\":{" + fields + "}}]}").Errors);
        Assert.Equal("", One("\"n\":4,\"t\":{\"object\":3},\"other\":{\"script\":0},\"b\":255"));
        Assert.Equal("world.json(1,1): error: A has no inspector field hidden\nworld.json(1,1): error: A.n: \"x\" is no int", One("\"n\":\"x\",\"hidden\":1"));
        Assert.Equal("world.json(1,1): error: A.b: 256 is no byte", One("\"b\":256"));
        Assert.Contains("A.other", One("\"other\":{\"script\":1}"));
        Assert.Contains("A.t", One("\"t\":{\"script\":1}"));
        Assert.Contains("class B: no such script", Compile(source, "{\"scripts\":[{\"class\":\"B\",\"object\":1}]}").Errors.Single());
        const string twins = "using UdonSharp; public class A : UdonSharpBehaviour { } namespace N { public class A : UdonSharpBehaviour { } } namespace M { public class C : UdonSharpBehaviour { } } namespace N { public class C : UdonSharpBehaviour { } }";
        Assert.Empty(Compile(twins, "{\"scripts\":[{\"class\":\"A\",\"object\":1},{\"class\":\"N.A\",\"object\":1}]}").Errors);
        Assert.Contains("class C: ambiguous", Compile(twins, "{\"scripts\":[{\"class\":\"C\",\"object\":1}]}").Errors.Single());
        Assert.Single(Compile(source, "{").Errors);
        Assert.Single(Compile(source, "{\"scripts\":[7]}").Errors);
    }

    [Fact]
    public void an_asset_is_not_an_object_of_the_scene()
    {
        var source = Class("public Material m; public Transform t; public UnityEngine.Object any; public Mesh[] meshes;");
        string One(string fields) => string.Join("\n", Compile(source, "{\"scripts\":[{\"class\":\"A\",\"object\":1,\"fields\":{" + fields + "}}]}").Errors);
        Assert.Equal("", One("\"m\":{\"asset\":1},\"t\":{\"object\":1},\"any\":{\"asset\":2},\"meshes\":[{\"asset\":3},null]"));
        Assert.Equal("", One("\"any\":{\"object\":2}"));
        Assert.Contains("A.m: ", One("\"m\":{\"object\":1}"));
        Assert.Contains("A.t: ", One("\"t\":{\"asset\":1}"));
        Assert.Contains("A.meshes[0]: ", One("\"meshes\":[{\"object\":1}]"));
        Assert.Contains("A.m: ", One("\"m\":{\"asset\":0}"));
    }

    [Fact]
    public void the_module_says_which_events_an_object_wants()
    {
        var source = Usings + "public class A : UdonSharpBehaviour { public override void Interact() { } }\n"
            + "public class B : A { void OnDrop() { } }\n"
            + "public class C : UdonSharpBehaviour { private void OnPickup() { } }\n"
            + "public class D : UdonSharpBehaviour { void Update() { } }\n";
        string On(string name, int target) => "{\"class\":\"" + name + "\",\"object\":" + target + "}";
        ModuleRun Of(params string[] scripts)
        {
            var o = Compile(source, "{\"scripts\":[" + string.Join(",", scripts) + "]}");
            Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
            return new ModuleRun(o.Wasm);
        }
        using var m = Of(On("A", 1), On("B", 2), On("C", 3), On("A", 3), On("D", 4));
        Assert.Equal(new[] { 0, 1, 5, 3, 0, 0 }, new[] { 0, 1, 2, 3, 4, 5 }.Select(i => (int)m.Invoke("wants", i)));
        using var none = Of(On("D", 4));
        Assert.Null(none.Instance.GetFunction("wants"));
    }

    [Fact]
    public void the_world_knows_the_classes_of_scripts()
    {
        var source = Class("public B b;") + "public abstract class B : UdonSharpBehaviour { }\npublic class C : B { }\npublic class D : C { }\n";
        string One(string name, int k) => string.Join("\n", Compile(source,
            "{\"scripts\":[{\"class\":\"A\",\"object\":1,\"fields\":{\"b\":{\"script\":" + k + "}}},{\"class\":\"" + name + "\",\"object\":2}]}").Errors);
        Assert.Equal("", One("C", 1));
        Assert.Equal("", One("D", 1));
        Assert.Contains("A.b", One("D", 0));
        Assert.Equal("world.json(1,1): error: class B: abstract", One("B", 1));
    }

    [Fact]
    public void the_same_input_gives_the_same_bytes()
    {
        var files = Directory.GetFiles(Path.Combine(AppContext.BaseDirectory, "scripts"), "*.cs").Select(p => (Path.GetFileName(p), File.ReadAllText(p))).ToList();
        const string world = "{\"scripts\":[{\"class\":\"Texts\",\"object\":1},{\"class\":\"Counter\",\"object\":2,\"fields\":{\"count\":3}},{\"class\":\"Arrays\",\"object\":2}]}";
        var one = Compiler.Compile(files, "world.json", world);
        Assert.Empty(one.Errors);
        Assert.Equal(one.Wasm, Compiler.Compile(files, "world.json", world).Wasm);
        files.Reverse();
        Assert.Equal(one.Wasm, Compiler.Compile(files, "world.json", world).Wasm);
    }
}
