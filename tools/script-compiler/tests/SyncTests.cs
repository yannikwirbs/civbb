// What travels between clients (ADR 0297): in the module alone, .NET has no other client.
using System.Text;
using Xunit;

namespace Civbb.ScriptCompiler.Tests;

public class SyncTests
{
    const string Usings = "using UnityEngine; using UdonSharp; using VRC.SDKBase; using VRC.SDK3.UdonNetworkCalling;\n";

    static ModuleRun Run(string source, string world)
    {
        var o = Compiler.Compile(new[] { ("A.cs", source) }, "world.json", world);
        Assert.True(o.Errors.Count == 0, string.Join("\n", o.Errors));
        var m = new ModuleRun(o.Wasm);
        m.Start();
        return m;
    }

    static string World(params (string Class, int Object)[] scripts) =>
        "{\"scripts\":[" + string.Join(",", scripts.Select(s => $"{{\"class\":\"{s.Class}\",\"object\":{s.Object}}}")) + "]}";

    static byte[] Save(ModuleRun m, int script)
    {
        m.Scene.Saved = null;
        m.Invoke("save", script);
        return m.Scene.Saved;
    }

    static void Load(ModuleRun m, int script, byte[] bytes)
    {
        m.Scene.Incoming = bytes;
        m.Invoke("load", script, bytes.Length);
    }

    static List<string> Logged(ModuleRun m, Action a)
    {
        int before = m.Scene.Logs.Count;
        a();
        return m.Scene.Logs.Skip(before).ToList();
    }

    [Fact]
    public void synced_fields_go_from_one_instance_to_the_other()
    {
        var dir = Path.Combine(AppContext.BaseDirectory, "scripts");
        using var m = Run(File.ReadAllText(Path.Combine(dir, "Synced.cs")), File.ReadAllText(Path.Combine(dir, "Synced.json")));
        string last = null;
        for (int round = 0; round < 3; round++)
        {
            if (round > 0) m.Event(0, 1); // Interact on the first
            byte[] bytes = null;
            var saved = Assert.Single(Logged(m, () => bytes = Save(m, 0)));
            var loaded = Logged(m, () => Load(m, 1, bytes));
            Assert.StartsWith("save ", saved);
            Assert.Equal("load " + saved[5..], loaded[^1]);
            // setters run for what is new, and an array's always does
            var setters = round == 0 ? new[] { "bits" } : new[] { "score", "title", "bits" };
            Assert.Equal(setters, loaded.SkipLast(1).Select(l => l.Split(' ')[0]));
            var again = Logged(m, () => Load(m, 1, bytes));
            Assert.Equal(new[] { "bits", "load" }, again.Select(l => l.Split(' ')[0]));
            Assert.Equal(bytes, Save(m, 1));
            Assert.NotEqual(last, saved);
            last = saved;
        }
        Assert.Contains("True", last);
        Assert.Contains("'Ada' null '' 'Caf\u00e9 2'", last);
    }

    const string Parts = Usings + @"
public class A : UdonSharpBehaviour
{
    [UdonSynced] bool b = true;
    [UdonSynced] int[] a = { 1, 2 };
    [UdonSynced] string s = ""hi"";
    [UdonSynced] string[] t = { ""x"" };
    public override void OnDeserialization() { Debug.Log(""load""); }
}
public class Other : UdonSharpBehaviour { [UdonSynced] bool c = true; [UdonSynced] int[] a = { 1, 2 }; [UdonSynced] string s = ""hi""; [UdonSynced] string[] t = { ""x"" }; }
";

    [Fact]
    public void bytes_that_do_not_parse_change_nothing()
    {
        using var m = Run(Parts, World(("A", 1), ("Other", 2)));
        var good = Save(m, 0);
        // hash, b, a's length and 2 ints, s's length and 2 units, t's length, its one string's length and unit
        Assert.Equal(4 + 1 + 2 + 8 + 2 + 4 + 2 + 2 + 2, good.Length);
        var bad = Enumerable.Range(0, good.Length).Select(n => good[..n]).ToList();
        bad.Add(good.Append((byte)0).ToArray());
        bad.Add(Save(m, 1)); // another class's
        byte[] With(int at, params byte[] what)
        {
            var copy = good.ToArray();
            what.CopyTo(copy, at);
            return copy;
        }
        bad.Add(With(4, 2)); // no bool
        foreach (int length in new[] { 5, 15, 21, 23 })
        {
            bad.Add(With(length, 0xFE, 0xFF));
            bad.Add(With(length, 0, 0x80));
            bad.Add(With(length, (byte)(good[length] + 1), 0));
        }
        bad.Add(new byte[8193]);
        foreach (var bytes in bad)
        {
            // something a load would change
            Assert.Empty(Logged(m, () => Load(m, 0, bytes)));
            Assert.Equal(good, Save(m, 0));
        }
        Assert.Equal("load", Assert.Single(Logged(m, () => Load(m, 0, With(4, 0)))));
        Assert.Equal(With(4, 0), Save(m, 0));
        Load(m, 0, With(5, 0xFF, 0xFF)[..7].Concat(good[15..]).ToArray()); // a null array
        Assert.Equal(good.Length - 8, Save(m, 0).Length);
        // no script
        foreach (int n in new[] { -1, 2 }) { Assert.Null(Save(m, n)); Load(m, n, good); }
    }

    [Fact]
    public void more_than_fits_is_not_sent()
    {
        using var m = Run(Usings + "public class A : UdonSharpBehaviour { [UdonSynced] string s; [UdonSynced] long[] a; "
            + "public override void Interact() { a = new long[1024]; } void Start() { a = new long[1023]; } }", World(("A", 1)));
        Assert.Equal(8192, Save(m, 0).Length);
        m.Event(0, 1);
        Assert.Null(Save(m, 0));
        Assert.Equal("A: synced fields over 8192 bytes are not sent", m.Scene.Logs[^1]);
    }

    [Fact]
    public void a_network_event_calls_only_what_may_be_called()
    {
        using var m = Run(Usings + @"
public class Base : UdonSharpBehaviour
{
    public virtual void Virtual() { Debug.Log(""base""); }
    public void Inherited() { Debug.Log(""inherited""); }
}
public class A : Base
{
    public override void Virtual() { Debug.Log(""derived""); }
    public void Open() { Debug.Log(""open""); }
    public void _Hidden() { Debug.Log(""hidden""); }
    [NetworkCallable] public void _Marked() { Debug.Log(""marked""); }
    void Private() { Debug.Log(""private""); }
    public void Takes(int n) { Debug.Log(""takes""); }
    public static void Static() { Debug.Log(""static""); }
    void Unused() { SendCustomNetworkEvent(VRC.Udon.Common.Interfaces.NetworkEventTarget.All, ""Open""); }
}", World(("A", 1)));
        List<string> Receive(int script, string name) => Logged(m, () =>
        {
            m.Scene.Incoming = Encoding.Unicode.GetBytes(name);
            m.Invoke("receive", script, name.Length);
        });
        var called = new[] { "Virtual", "Inherited", "Open", "_Hidden", "_Marked", "Private", "Takes", "Static", "Start", "Nothing", "" }
            .SelectMany(n => Receive(0, n)).ToList();
        Assert.Equal(new[] { "derived", "inherited", "open", "marked" }, called);
        Assert.Empty(Receive(1, "Open"));
        Assert.Empty(Receive(-1, "Open"));
        Assert.Empty(Receive(0, new string('a', 257)));
    }

    [Fact]
    public void a_new_owner_is_told()
    {
        using var m = Run(Usings + @"
public class A : UdonSharpBehaviour
{
    void Start() { Debug.Log(""start""); }
    public override void OnOwnershipTransferred(VRCPlayerApi player) { Debug.Log(""A "" + player.playerId); }
}
public class B : A { public override void OnOwnershipTransferred(VRCPlayerApi player) { Debug.Log(""B "" + player.playerId); } }
public class C : UdonSharpBehaviour { }", World(("A", 1), ("B", 1), ("A", 2), ("C", 1)));
        m.Scene.Join(2);
        Assert.Equal(new[] { "A 2", "B 2" }, Logged(m, () => m.Invoke("owned", 1, 2)));
        Assert.Equal(new[] { "A 2" }, Logged(m, () => m.Invoke("owned", 2, 2)));
        Assert.Empty(Logged(m, () => m.Invoke("owned", 3, 2)));
        Assert.Equal(4, m.Invoke("scripts"));
        Assert.Equal(2, m.Invoke("object_of", 2));
    }

    [Fact]
    public void the_mode_says_how_a_script_is_synced()
    {
        var modes = new (string Mode, bool Fields, int Sync)[]
        {
            (null, false, 0), (null, true, 1), ("Any", false, 0), ("Any", true, 1), ("Continuous", false, 0), ("Continuous", true, 1),
            ("Manual", false, 2), ("Manual", true, 2), ("None", false, 0), ("NoVariableSync", false, 0),
        };
        var source = new StringBuilder(Usings);
        for (int i = 0; i < modes.Length; i++)
        {
            if (modes[i].Mode != null) source.Append($"[UdonBehaviourSyncMode(BehaviourSyncMode.{modes[i].Mode})] ");
            source.Append($"public class C{i} : UdonSharpBehaviour {{ {(modes[i].Fields ? "[UdonSynced] int n;" : "")} }}\n");
        }
        source.Append("public class Derived : C7 { }\n");
        var classes = Enumerable.Range(0, modes.Length).Select(i => ($"C{i}", i + 1)).Append(("Derived", 0)).ToArray();
        using var m = Run(source.ToString(), World(classes));
        Assert.Equal(modes.Select(x => x.Sync).Append(2), Enumerable.Range(0, classes.Length).Select(i => (int)m.Invoke("sync", i)));
        Assert.Equal(0, m.Invoke("sync", classes.Length));
        Assert.Equal(0, m.Invoke("object_of", classes.Length - 1));
    }

    [Fact]
    public void only_scripts_that_need_it_have_the_exports()
    {
        using var quiet = Run(Usings + "public class A : UdonSharpBehaviour { int n; }", World(("A", 1)));
        using var sends = Run(Usings + "public class A : UdonSharpBehaviour { void Start() { SendCustomNetworkEvent(VRC.Udon.Common.Interfaces.NetworkEventTarget.Owner, \"Go\"); "
            + "RequestSerialization(); } }", World(("A", 1)));
        foreach (var name in new[] { "scripts", "object_of", "sync", "save", "load", "receive", "owned" })
        {
            Assert.Null(quiet.Instance.GetFunction(name));
            Assert.NotNull(sends.Instance.GetFunction(name));
        }
        Assert.Equal(new[] { "send 0 1 Go", "request_state 0" }, sends.Scene.Trace);
    }

    [Fact]
    public void a_synced_url_is_an_error_with_a_place()
    {
        var o = Compiler.Compile(new[] { ("A.cs", Usings + "public class A : UdonSharpBehaviour { [UdonSynced] VRCUrl url; }") }, "world.json", World(("A", 1)));
        Assert.StartsWith("A.cs(2,", Assert.Single(o.Errors));
    }
}
