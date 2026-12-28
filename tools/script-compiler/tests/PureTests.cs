// Every function of the pure library, in a module and in .NET, on the same random inputs: equal bits.
using System.Reflection;
using Wasmtime;
using Xunit;

namespace Civbb.ScriptCompiler.Tests;

public class PureTests
{
    const BindingFlags All = BindingFlags.Instance | BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;

    static IEnumerable<FieldInfo> Fields(Type t) => t.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic).OrderBy(f => f.MetadataToken);

    static readonly float[] Special = { 0f, -0f, 1f, -1f, 1e-6f, -1e-5f, 1e-5f, 90f, -90f, 180f, 360f, 0.5f, float.NaN, float.PositiveInfinity, float.NegativeInfinity, 1e20f, 1e-30f };
    static float Float(Random r) => r.Next(10) switch
    {
        0 => Special[r.Next(Special.Length)],
        1 => (float)(r.NextDouble() * 2000 - 1000),
        2 or 3 or 4 => (float)(r.NextDouble() * 2 - 1),
        _ => (float)(r.NextDouble() * 20 - 10)
    };

    // A random value of t; its leaves are appended to the arguments.
    static object Make(Type t, Random r, List<ValueBox> leaves)
    {
        if (t.IsByRef) t = t.GetElementType();
        if (t == typeof(float)) { var v = Float(r); leaves.Add(v); return v; }
        if (t == typeof(int)) { var v = r.Next(4) == 0 ? (int)r.NextInt64(int.MinValue + 1, int.MaxValue) : r.Next(-20, 20); leaves.Add(v); return v; }
        if (t == typeof(bool)) { var v = r.Next(2) == 0; leaves.Add(v ? 1 : 0); return v; }
        if (!t.IsValueType) throw new NotSupportedException(t.FullName);
        var o = Activator.CreateInstance(t);
        foreach (var f in Fields(t)) f.SetValue(o, Make(f.FieldType, r, leaves));
        return o;
    }

    static void Flatten(object o, List<object> to)
    {
        if (o is float or int) to.Add(o);
        else if (o is bool b) to.Add(b ? 1 : 0);
        else foreach (var f in Fields(o.GetType())) Flatten(f.GetValue(o), to);
    }

    static bool Same(object a, object b) => a is float x && b is float y
        ? BitConverter.SingleToInt32Bits(x) == BitConverter.SingleToInt32Bits(y) || float.IsNaN(x) && float.IsNaN(y)
        : a.Equals(b);

    // As the compiler names its exports.
    static string Name(MethodBase m) => $"{m.DeclaringType.FullName}.{m.Name}({string.Join(",", m.GetParameters().Select(p => p.ParameterType.FullName))})";

    [Fact]
    public void pure_library_equals_dotnet()
    {
        const string world = "{\"scripts\":[]}";
        var files = Array.Empty<(string, string)>();
        var output = Compiler.Compile(files, "world.json", world, exportPure: true);
        Assert.Empty(output.Errors);
        using var module = new ModuleRun(output.Wasm);
        var managed = new ManagedRun(files, world);
        var methods = managed.Assembly.GetTypes().SelectMany(t => t.GetMembers(All)).OfType<MethodBase>().ToLookup(Name);
        var differ = new List<string>();
        Assert.True(output.Pure.Count > 70, $"only {output.Pure.Count} functions");
        foreach (var name in output.Pure)
        {
            var m = methods[name].Single();
            var r = new Random(213);
            for (int i = 0; i < 1000; i++)
            {
                var leaves = new List<ValueBox>();
                object self = m.IsStatic || m.IsConstructor ? null : Make(m.DeclaringType, r, leaves);
                var args = m.GetParameters().Select(p => Make(p.ParameterType, r, leaves)).ToArray();
                // named difference (ADR 0279): out of an int's range a conversion saturates
                if (m.Name is "FloorToInt" or "CeilToInt" or "RoundToInt" && !(Math.Abs((float)args[0]) < 2e9f)) continue;
                object result = m is ConstructorInfo k ? k.Invoke(args) : m.Invoke(self, args);
                var want = new List<object>();
                if (result != null) Flatten(result, want);
                var got = module.Invoke(name, leaves.ToArray()) switch { null => new object[0], object[] a => a, var one => new[] { one } };
                var refs = new List<object>();
                for (int j = 0; j < args.Length; j++) if (m.GetParameters()[j].ParameterType.IsByRef) Flatten(args[j], refs);
                if (self != null && got.Length > want.Count + refs.Count) Flatten(self, want); // a method that writes this
                want.AddRange(refs);
                if (got.Length == want.Count && got.Zip(want).All(p => Same(p.First, p.Second))) continue;
                differ.Add($"{name}: input {i}: want {string.Join(",", want)} got {string.Join(",", got)}");
                break;
            }
        }
        Assert.True(differ.Count == 0, string.Join("\n", differ));
    }
}
