// The classes of the scripts: their numbers, their fields over the chain of bases and their virtual calls.
using Microsoft.CodeAnalysis;

namespace Civbb.ScriptCompiler;

public sealed partial class Compiler
{
    // A class and all that derive from it have the numbers First to Last.
    readonly Dictionary<ITypeSymbol, (int First, int Last)> numbers = new(SymbolEqualityComparer.Default);
    readonly Dictionary<IMethodSymbol, Func> dispatchers = new(SymbolEqualityComparer.Default);

    internal static bool IsBehaviour(ITypeSymbol t) => t is { Name: "UdonSharpBehaviour", ContainingNamespace.Name: "UdonSharp" };

    // t and its bases below UdonSharpBehaviour, the most derived first.
    internal static IEnumerable<INamedTypeSymbol> Chain(ITypeSymbol t)
    {
        for (var b = t as INamedTypeSymbol; b != null && !IsBehaviour(b); b = b.BaseType) yield return b;
    }

    internal static bool IsA(ITypeSymbol t, ITypeSymbol of)
    {
        for (; t != null; t = t.BaseType) if (SymbolEqualityComparer.Default.Equals(t, of)) return true;
        return false;
    }

    // Those of a base come first, so that they lie at the same place in every class derived from it.
    internal static IEnumerable<IFieldSymbol> ScriptFields(ITypeSymbol t) => Chain(t).Reverse().SelectMany(Types.Fields);

    // The property a FieldChangeCallback field names, or null without the attribute.
    internal static string Callback(IFieldSymbol f) => f.GetAttributes()
        .FirstOrDefault(a => a.AttributeClass.Name == "FieldChangeCallbackAttribute")?.ConstructorArguments.FirstOrDefault().Value as string;

    // The property, when it can take the field's value.
    internal static IPropertySymbol CallbackProperty(IFieldSymbol f, string name)
    {
        var p = Chain(f.ContainingType).SelectMany(t => t.GetMembers(name).OfType<IPropertySymbol>()).FirstOrDefault();
        if (p == null || p.IsStatic || !SymbolEqualityComparer.Default.Equals(p.Type, f.Type)) return null;
        for (var b = p; b != null; b = b.OverriddenProperty) if (b.SetMethod != null) return p;
        return null;
    }

    // In preorder over the hierarchy, from 1.
    void Number(List<INamedTypeSymbol> scripts)
    {
        int next = 1;
        void Below(ITypeSymbol parent)
        {
            foreach (var t in scripts.Where(t => SymbolEqualityComparer.Default.Equals(t.BaseType, parent)))
            {
                int first = next++;
                Below(t);
                numbers[t] = (first, next - 1);
            }
        }
        var root = comp.GetTypeByMetadataName("UdonSharp.UdonSharpBehaviour");
        Below(root);
        numbers[root] = (1, next - 1);
    }

    internal (int First, int Last) Numbers(ITypeSymbol t) => numbers[t];

    // The method of a script that m overrides first.
    IMethodSymbol RootOf(IMethodSymbol m)
    {
        while (m.OverriddenMethod is { } o && IsScript(o.ContainingType)) m = o;
        return m;
    }

    // Whether a call of m through a reference may reach another method.
    internal bool Overridable(IMethodSymbol m) => (m.IsVirtual || m.IsAbstract || m.IsOverride) && IsScript(m.ContainingType);

    // What a virtual call of m calls. All instances are known, so it is the one implementation among their classes,
    // or else a function that chooses by the class of `this`.
    internal Func Virtual(IMethodSymbol m)
    {
        var root = RootOf(m.OriginalDefinition);
        if (dispatchers.TryGetValue(root, out var done)) return done;
        var impls = World.Select(i => i.Class).Distinct<INamedTypeSymbol>(SymbolEqualityComparer.Default)
            .Where(k => IsA(k, root.ContainingType))
            .Select(k => (number: numbers[k].First, method: Chain(k).Append(root.ContainingType).SelectMany(t => t.GetMembers().OfType<IMethodSymbol>())
                .First(x => SymbolEqualityComparer.Default.Equals(RootOf(x), root))))
            .OrderBy(x => x.number)
            .GroupBy(x => x.method, x => x.number, (IEqualityComparer<IMethodSymbol>)SymbolEqualityComparer.Default)
            .ToList();
        if (impls.Count == 1) return dispatchers[root] = Use(impls[0].Key).Func;

        var (p, r) = Signature(root, new Method());
        var f = dispatchers[root] = NewFunc("virtual " + root.ToDisplayString(), p, r);
        if (impls.Count > 0)
        {
            int number = f.Local(V.I32);
            f.Get(0); f.Load32(); f.Load32(8); f.Set(number);
            foreach (var impl in impls)
            {
                int n = 0;
                foreach (var k in impl)
                {
                    f.Get(number); f.I32(k); f.Op(0x46);
                    if (n++ > 0) f.Op(0x72);
                }
                var branch = f.Op(0x04);
                branch.Label = new Label();
                branch.Results = Array.Empty<byte>();
                for (int i = 0; i < p.Length; i++) f.Get(i);
                f.Call(Use(impl.Key).Func);
                f.Op(0x0F);
                f.Op(0x0B);
            }
        }
        f.Op(0x00);
        return f;
    }

    // What SendCustomEvent calls: the public method without parameters of that name of the script's class, if there is one.
    Func customEvent, networkEvent;
    internal Func CustomEvent() => customEvent ??= Named("custom event", _ => true);

    // What an event from the network calls: of those, not the names that begin with `_`, unless marked for it.
    internal Func NetworkEvent() => networkEvent ??= Named("network event", methods => !methods.Key.StartsWith('_')
        || methods.Any(m => m.GetAttributes().Any(a => a.AttributeClass.Name == "NetworkCallableAttribute")));

    // (script object, name): calls the method of that name, if `may` lets it.
    Func Named(string what, Func<IGrouping<string, IMethodSymbol>, bool> may)
    {
        var f = NewFunc(what, new[] { V.I32, V.I32 }, Array.Empty<byte>());
        void If()
        {
            var branch = f.Op(0x04);
            branch.Label = new Label();
            branch.Results = Array.Empty<byte>();
        }
        foreach (var k in World.Select(i => i.Class).Distinct<INamedTypeSymbol>(SymbolEqualityComparer.Default).OrderBy(k => numbers[k].First))
        {
            f.Get(0); f.Load32(); f.Load32(8); f.I32(numbers[k].First); f.Op(0x46);
            If();
            var named = Chain(k).SelectMany(t => t.GetMembers().OfType<IMethodSymbol>())
                .Where(m => m.MethodKind == MethodKind.Ordinary && !m.IsStatic && m.Parameters.Length == 0
                    && m.DeclaredAccessibility == Accessibility.Public).GroupBy(m => m.Name, StringComparer.Ordinal);
            foreach (var name in named.Where(may))
            {
                f.Get(1); f.I32(Memory.String(name.Key)); f.Call(Runtime("Strings", "Equal"));
                If();
                var to = Use(name.First()).Func; // the most derived
                f.Get(0); f.Call(to);
                foreach (var _ in to.Results) f.Op(0x1A);
                f.Op(0x0F);
                f.Op(0x0B);
            }
            f.Op(0x0F);
            f.Op(0x0B);
        }
        return f;
    }
}
