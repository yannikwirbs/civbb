// A compiled module in Wasmtime, its imports made from api.txt and answered by a scene.
using System.Runtime.InteropServices;
using Wasmtime;

namespace Civbb.ScriptCompiler.Tests;

sealed class ModuleRun : IDisposable
{
    const ulong Fuel = 2_000_000_000; // per call: ends an endless loop

    public ulong Budget = Fuel;

    static readonly Engine Engine = new(new Config().WithFuelConsumption(true));

    // name -> parameters and results, as api.txt has them
    public static readonly Dictionary<string, (ValueKind[] P, ValueKind[] R)> Api = File.ReadAllLines(Path.Combine(AppContext.BaseDirectory, "api.txt"))
        .Where(l => l.Length > 0).ToDictionary(l => l[..l.IndexOf('(')], l =>
        {
            var parts = l[l.IndexOf('(')..].Split(" -> ");
            return (Kinds(parts[0]), Kinds(parts[1]));
        });

    static ValueKind[] Kinds(string s) => s.Trim('(', ')').Split(", ", StringSplitOptions.RemoveEmptyEntries)
        .Select(t => t switch { "i32" => ValueKind.Int32, "i64" => ValueKind.Int64, "f32" => ValueKind.Float32, "f64" => ValueKind.Float64, _ => throw new FormatException(t) }).ToArray();

    readonly Store store = new(Engine);
    readonly Module module;
    public readonly Instance Instance;
    public readonly Scene Scene = new();
    public Memory Memory => Instance.GetMemory("memory");

    public static Module Load(byte[] wasm)
    {
        var error = Module.Validate(Engine, wasm);
        if (error != null) throw new InvalidOperationException("not a valid module: " + error);
        return Module.FromBytes(Engine, "world", wasm);
    }

    public ModuleRun(byte[] wasm)
    {
        module = Load(wasm);
        using var linker = new Linker(Engine);
        foreach (var (name, (p, r)) in Api)
            linker.DefineFunction("civbb:world@0", name, (Caller caller, ReadOnlySpan<ValueBox> a, Span<ValueBox> results) =>
            {
                var args = new object[p.Length];
                for (int i = 0; i < p.Length; i++) args[i] = Unbox(a[i], p[i]);
                int at = Text(name);
                if (at >= 0)
                {
                    var text = new string(MemoryMarshal.Cast<byte, char>(caller.GetMemory("memory").GetSpan((int)args[at], (int)args[at + 1] * 2)));
                    args = args.Take(at).Append(text).Concat(args.Skip(at + 2)).ToArray();
                }
                if (name == "state")
                {
                    Scene.Saved = caller.GetMemory("memory").GetSpan((int)args[0], (int)args[1]).ToArray();
                    return;
                }
                if (name == "read_state")
                {
                    Scene.Incoming.CopyTo(caller.GetMemory("memory").GetSpan((int)args[0], Scene.Incoming.Length));
                    return;
                }
                if (name is "get_text" or "player_name")
                {
                    var text = name == "get_text" ? Scene.Text((int)args[0], (int)args[1]) : Scene.PlayerName((int)args[0]);
                    text.AsSpan().CopyTo(MemoryMarshal.Cast<byte, char>(caller.GetMemory("memory").GetSpan((int)args[^1], text.Length * 2)));
                    return;
                }
                var got = Scene.Call(name, args);
                for (int i = 0; i < r.Length; i++) results[i] = Box(got[i]);
            }, p, r);
        store.Fuel = Fuel;
        Instance = linker.Instantiate(store, module);
    }

    // Where among an import's parameters a string's address and length are, or -1.
    static int Text(string name) => name switch { "log" or "button" or "axis" or "name_id" => 0, "set_text" or "send" => 2, _ => -1 };

    static object Unbox(ValueBox v, ValueKind k) => k switch
    {
        ValueKind.Int32 => (object)v.AsInt32(), ValueKind.Int64 => v.AsInt64(), ValueKind.Float32 => v.AsSingle(), _ => v.AsDouble()
    };
    public static ValueBox Box(object o) => o switch { int i => i, long l => l, float f => f, double d => d, _ => throw new InvalidCastException() };

    public object Invoke(string name, params ValueBox[] a) { store.Fuel = Budget; return Instance.GetFunction(name).Invoke(a); }
    public void Start() => Invoke("start");
    public void Update() { Scene.NextFrame(); Invoke("update"); }
    // a module without scripts for any event has no such export
    public void Event(int number, int target) { if (Instance.GetFunction("event") != null) Invoke("event", number, target); }

    public void PlayerEvent(int number, int player) { if (Instance.GetFunction("player_event") != null) Invoke("player_event", number, player); }

    public void Dispose() { store.Dispose(); module.Dispose(); }
}
