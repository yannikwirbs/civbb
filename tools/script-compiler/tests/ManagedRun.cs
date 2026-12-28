// The same scripts and library compiled and run by .NET.
using System.Reflection;
using System.Runtime.Loader;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Civbb.ScriptCompiler.Tests;

sealed class ManagedRun
{
    const BindingFlags All = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;

    // by the numbers of Event in crates/script-host/src/actor.rs
    public static readonly string[] Events = { "Interact", "OnPickup", "OnDrop", "OnPickupUseDown", "OnPickupUseUp" };

    static readonly string[] PlayerEvents = { "OnPlayerJoined", "OnPlayerLeft" };

    public readonly Assembly Assembly;
    public readonly Scene Scene = new();
    readonly List<object> scripts = new();
    readonly MethodInfo get, player, delayed;
    readonly List<int> objects = new();
    readonly HashSet<int> started = new();
    readonly HashSet<int> enabled = new(); // told OnEnable, or would have been, and not OnDisable since
    List<int> order;

    public ManagedRun(IEnumerable<(string Path, string Text)> files, string worldJson)
    {
        // MANAGED: where a script spells out for .NET what only the module does by itself
        var parse = new CSharpParseOptions(LanguageVersion.CSharp9, preprocessorSymbols: new[] { "MANAGED" });
        var sources = files.Concat(Compiler.Library().Where(l => !l.Path.StartsWith("library/runtime/") && l.Path != "library/extern/Host.cs"))
            .Append(("Host.cs", File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "managed", "Host.cs"))));
        var refs = ((string)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES")).Split(Path.PathSeparator)
            .Where(p => Path.GetFileName(p).StartsWith("System.")).Append(typeof(Scene).Assembly.Location).Distinct()
            .Select(p => MetadataReference.CreateFromFile(p));
        var comp = CSharpCompilation.Create("managed" + Guid.NewGuid().ToString("N"), sources.Select(s => CSharpSyntaxTree.ParseText(s.Item2, parse, s.Item1)),
            refs, new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, optimizationLevel: OptimizationLevel.Release));
        var image = new MemoryStream();
        var result = comp.Emit(image);
        if (!result.Success) throw new InvalidOperationException(string.Join("\n", result.Diagnostics.Where(d => d.Severity == DiagnosticSeverity.Error).Take(10)));
        image.Position = 0;
        Assembly = AssemblyLoadContext.Default.LoadFromStream(image);

        var host = Assembly.GetType("UnityEngine.Host", true);
        host.GetField("scene").SetValue(null, Scene);
        get = host.GetMethod("Get");
        delayed = host.GetMethod("RunDelayed");
        player = host.GetMethod("Player");
        host.GetField("switched").SetValue(null, (Action)Switch);
        var all = (System.Collections.IList)host.GetField("scripts").GetValue(null);
        var world = JsonDocument.Parse(worldJson).RootElement.GetProperty("scripts").EnumerateArray().ToList();
        foreach (var s in world)
        {
            var o = Activator.CreateInstance(Assembly.GetType(s.GetProperty("class").GetString(), true));
            Assembly.GetType("UnityEngine.Object").GetField("handle", All).SetValue(o, s.GetProperty("object").GetInt32());
            scripts.Add(o);
            objects.Add(s.GetProperty("object").GetInt32());
            all.Add(o);
        }
        for (int i = 0; i < world.Count; i++)
        {
            if (world[i].TryGetProperty("fields", out var fields))
                foreach (var f in fields.EnumerateObject())
                {
                    var field = Chain(scripts[i]).Select(t => t.GetField(f.Name, All | BindingFlags.DeclaredOnly)).First(x => x != null);
                    field.SetValue(scripts[i], Value(field.FieldType, f.Value));
                }
            foreach (var f in Chain(scripts[i]).SelectMany(t => t.GetFields(All | BindingFlags.DeclaredOnly)))
                if (f.FieldType.IsArray && f.FieldType.GetElementType().Name != "VRCPlayerApi" && f.GetValue(scripts[i]) == null && (f.IsPublic || f.CustomAttributes.Any(a => a.AttributeType.Name == "SerializeFieldAttribute")))
                    f.SetValue(scripts[i], Array.CreateInstance(f.FieldType.GetElementType(), 0));
        }
    }

    object Value(Type t, JsonElement v)
    {
        if (v.ValueKind == JsonValueKind.Null) return null;
        if (t.IsArray)
        {
            var a = Array.CreateInstance(t.GetElementType(), v.GetArrayLength());
            for (int i = 0; i < a.Length; i++) a.SetValue(Value(t.GetElementType(), v[i]), i);
            return a;
        }
        if (t.IsEnum) return Enum.ToObject(t, v.GetInt32());
        if (t == typeof(char)) return v.GetString()[0];
        if (t.IsPrimitive || t == typeof(string)) return JsonSerializer.Deserialize(v.GetRawText(), t);
        if (t.IsValueType)
        {
            var o = Activator.CreateInstance(t);
            foreach (var p in v.EnumerateObject()) { var f = t.GetField(p.Name, All); f.SetValue(o, Value(f.FieldType, p.Value)); }
            return o;
        }
        if (v.TryGetProperty("script", out var k)) return scripts[k.GetInt32()];
        if (v.TryGetProperty("asset", out var n)) return get.Invoke(null, new object[] { 0x40000000 + n.GetInt32(), t });
        return get.Invoke(null, new object[] { v.GetProperty("object").GetInt32(), t });
    }

    // The class of s and its bases, the most derived first: reflection does not give private members of a base.
    static IEnumerable<Type> Chain(object s)
    {
        for (var t = s.GetType(); t.Name != "UdonSharpBehaviour"; t = t.BaseType) yield return t;
    }

    // As Unity does: the most derived method of that name, private or not.
    static MethodInfo Message(object s, string name) => Chain(s)
        .Select(t => t.GetMethod(name, All | BindingFlags.DeclaredOnly, Type.EmptyTypes))
        .FirstOrDefault(m => m != null && m.ReturnType == typeof(void));

    bool Active(int i) => objects[i] == 0 || (int)Scene.Call("active_in_scene", new object[] { objects[i] })[0] != 0;

    void Begin(int i)
    {
        if (started.Add(i)) Message(scripts[i], "Start")?.Invoke(scripts[i], null);
    }

    static int Order(object s)
    {
        for (var t = s.GetType(); t != null; t = t.BaseType)
            foreach (var a in t.CustomAttributes)
                if (a.AttributeType.Name == "DefaultExecutionOrder") return (int)a.ConstructorArguments[0].Value;
        return 0;
    }

    // OnEnable and OnDisable for every script that is not as it was told; nothing before the fields are set.
    void Switch()
    {
        if (order == null) return;
        foreach (int i in order)
        {
            bool now = Active(i);
            if (now == enabled.Contains(i)) continue;
            if (now) enabled.Add(i); else enabled.Remove(i);
            Message(scripts[i], now ? "OnEnable" : "OnDisable")?.Invoke(scripts[i], null);
        }
    }

    public void Start()
    {
        order = Enumerable.Range(0, scripts.Count).OrderBy(i => Order(scripts[i])).ToList();
        Switch();
        foreach (int i in order)
            if (Message(scripts[i], "Start") != null && Active(i)) Begin(i);
    }

    public void Event(int number, int target)
    {
        for (int i = 0; i < scripts.Count; i++)
        {
            if (objects[i] != target || Message(scripts[i], Events[number]) is not { } m || !Active(i)) continue;
            Begin(i);
            m.Invoke(scripts[i], null);
        }
    }

    public void PlayerEvent(int number, int who)
    {
        var api = Assembly.GetType("VRC.SDKBase.VRCPlayerApi", true);
        for (int i = 0; i < scripts.Count; i++)
        {
            var m = Chain(scripts[i]).Select(t => t.GetMethod(PlayerEvents[number], All | BindingFlags.DeclaredOnly, new[] { api }))
                .FirstOrDefault(m => m != null && m.ReturnType == typeof(void));
            if (m == null || !Active(i)) continue;
            Begin(i);
            m.Invoke(scripts[i], new[] { player.Invoke(null, new object[] { who }) });
        }
    }

    public void Update()
    {
        Scene.NextFrame();
        Switch();
        Each("FixedUpdate");
        delayed.Invoke(null, null);
        foreach (int i in order)
        {
            if (!Active(i)) continue;
            Begin(i);
            Message(scripts[i], "Update")?.Invoke(scripts[i], null);
        }
        Each("LateUpdate");
        Each("PostLateUpdate");

        void Each(string name)
        {
            foreach (int i in order)
            {
                if (Message(scripts[i], name) is not { } m || !Active(i)) continue;
                Begin(i);
                m.Invoke(scripts[i], null);
            }
        }
    }
}
