// Which of a project's source files the world's scripts need, found by name (ADR 0292).
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Civbb.ScriptCompiler;

public static class Reach
{
    // Of `files`, in their order, those that declare a class of `worldJson`, and those that declare a type or an
    // extension method whose name one of these uses. Names are not bound: a file too many is compiled for nothing, one too
    // few would be an error that is none. None for a `world.json` that cannot be read: the compiler says why.
    public static List<(string Path, string Text)> Files(IReadOnlyList<(string Path, string Text)> files, string worldJson)
    {
        var parse = new CSharpParseOptions(LanguageVersion.CSharp9, preprocessorSymbols: Compiler.Symbols);
        SyntaxNode Parse(string text) => CSharpSyntaxTree.ParseText(text, parse).GetRoot();
        // what the library declares is the library's, though a project brings it along
        var library = Compiler.Library().SelectMany(f => Types(Parse(f.Text))).Select(FullName).ToHashSet(StringComparer.Ordinal);
        var declared = new Dictionary<string, List<int>>(StringComparer.Ordinal);
        void Declare(string name, int file)
        {
            if (!declared.TryGetValue(name, out var list)) declared[name] = list = new();
            list.Add(file);
        }
        var roots = files.Select(f => Parse(f.Text)).ToList();
        for (int i = 0; i < roots.Count; i++)
        {
            foreach (var type in Types(roots[i]))
            {
                var full = FullName(type);
                if (library.Contains(full)) continue;
                var name = Name(type);
                Declare(name, i);
                if (full != name) Declare(full, i);
                if (name.EndsWith("Attribute", StringComparison.Ordinal)) Declare(name[..^"Attribute".Length], i);
            }
            foreach (var m in roots[i].DescendantNodes().OfType<MethodDeclarationSyntax>())
                if (m.ParameterList.Parameters.FirstOrDefault()?.Modifiers.Any(SyntaxKind.ThisKeyword) == true)
                    Declare(m.Identifier.ValueText, i);
        }

        var reached = new bool[files.Count];
        var todo = new Queue<int>();
        void Use(string name)
        {
            if (!declared.TryGetValue(name, out var list)) return;
            foreach (var i in list)
            {
                if (reached[i]) continue;
                reached[i] = true;
                todo.Enqueue(i);
            }
        }
        try
        {
            using var doc = JsonDocument.Parse(worldJson);
            foreach (var s in doc.RootElement.GetProperty("scripts").EnumerateArray()) Use(s.GetProperty("class").GetString() ?? "");
        }
        catch (Exception e) when (e is JsonException or KeyNotFoundException or InvalidOperationException)
        {
            return new();
        }
        while (todo.TryDequeue(out var i))
            foreach (var n in roots[i].DescendantNodes().OfType<SimpleNameSyntax>()) Use(n.Identifier.ValueText);
        return files.Where((_, i) => reached[i]).ToList();
    }

    static IEnumerable<MemberDeclarationSyntax> Types(SyntaxNode root) => root.DescendantNodes().OfType<MemberDeclarationSyntax>()
        .Where(d => d is BaseTypeDeclarationSyntax or DelegateDeclarationSyntax);

    static string Name(SyntaxNode n) => n switch
    {
        BaseTypeDeclarationSyntax t => t.Identifier.ValueText,
        DelegateDeclarationSyntax d => d.Identifier.ValueText,
        BaseNamespaceDeclarationSyntax ns => ns.Name.ToString(),
        _ => null,
    };

    static string FullName(MemberDeclarationSyntax d) => string.Join(".", d.AncestorsAndSelf().Reverse().Select(Name).Where(n => n != null));
}
