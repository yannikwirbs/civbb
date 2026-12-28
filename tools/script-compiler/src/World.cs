// The input of a world: which script instances there are, on which objects, with which inspector values.
using System.Text.Json;
using Microsoft.CodeAnalysis;

namespace Civbb.ScriptCompiler;

sealed record Instance(INamedTypeSymbol Class, int Object, Dictionary<string, JsonElement> Fields);

static class World
{
    public static CompileError Fail(string path, string what) => new(path, 1, 1, what);

    public static List<Instance> Read(string path, string json, List<INamedTypeSymbol> scripts)
    {
        var list = new List<Instance>();
        try
        {
            using var doc = JsonDocument.Parse(json);
            foreach (var s in doc.RootElement.GetProperty("scripts").EnumerateArray())
            {
                var name = s.GetProperty("class").GetString();
                // the exporter writes the full name; by hand the simple one will do
                var found = scripts.Where(t => t.ToDisplayString() == name).ToList();
                if (found.Count == 0) found = scripts.Where(t => t.Name == name).ToList();
                if (found.Count != 1) throw Fail(path, $"class {name}: {(found.Count == 0 ? "no such script" : "ambiguous")}");
                if (found[0].IsAbstract) throw Fail(path, $"class {name}: abstract");
                var fields = new Dictionary<string, JsonElement>(StringComparer.Ordinal);
                if (s.TryGetProperty("fields", out var f))
                    foreach (var p in f.EnumerateObject()) fields[p.Name] = p.Value.Clone();
                list.Add(new Instance(found[0], s.GetProperty("object").GetInt32(), fields));
            }
        }
        catch (Exception e) when (e is JsonException or KeyNotFoundException or InvalidOperationException or FormatException)
        {
            throw Fail(path, e.Message);
        }
        return list;
    }

    static bool Untyped(ITypeSymbol t) => t is IArrayTypeSymbol a ? Untyped(a.ElementType)
        : t.SpecialType == SpecialType.System_Object || Types.IsPlayer(t); // nor a player

    // What Unity serializes and shows in the inspector.
    public static bool Serialized(IFieldSymbol f) =>
        (f.DeclaredAccessibility == Accessibility.Public || f.GetAttributes().Any(a => a.AttributeClass.Name == "SerializeFieldAttribute"))
        && !f.IsReadOnly && !Untyped(f.Type) && !f.GetAttributes().Any(a => a.AttributeClass.Name == "NonSerializedAttribute");
}
