// The whole compilation: binds the scripts against the library, numbers functions and writes the module.
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;
using Microsoft.CodeAnalysis.Text;

namespace Civbb.ScriptCompiler;

// An error with its place, found while a function is emitted: the rest of that function is not looked at.
sealed class CompileError : Exception
{
    public readonly string File;
    public readonly int Line, Column;
    public CompileError(string file, int line, int column, string what) : base($"{file}({line},{column}): error: {what}")
    {
        (File, Line, Column) = (file, line, column);
    }
    public static CompileError At(Location at, string what)
    {
        var s = at.GetLineSpan();
        return new(s.Path ?? "", s.StartLinePosition.Line + 1, s.StartLinePosition.Character + 1, what);
    }
}

// Wasm is null when there are errors. Exports: the pure library's functions, when they were asked for.
public sealed record Output(byte[] Wasm, IReadOnlyList<string> Errors, IReadOnlyList<string> Pure);

enum Layer { Script, Pure, Runtime, Extern }

sealed class Method
{
    public IMethodSymbol Symbol;
    public Func Func;
    public bool ThisByRef; // a struct method that writes its own fields
    public readonly List<IParameterSymbol> CopyOut = new();
}

public sealed partial class Compiler
{
    internal static readonly string[] Symbols = { "COMPILER_UDONSHARP", "UDONSHARP", "VRC_SDK_VRCSDK3", "UNITY_2019_4_OR_NEWER",
        "UNITY_2022_3_OR_NEWER", "UNITY_STANDALONE_WIN" };

    CSharpCompilation comp;
    readonly Dictionary<SyntaxTree, Layer> layers = new();
    readonly Dictionary<IMethodSymbol, Method> methods = new(SymbolEqualityComparer.Default);
    readonly Dictionary<IFieldSymbol, int> offsets = new(SymbolEqualityComparer.Default);
    readonly Queue<Method> todo = new();
    readonly List<Func> funcs = new();
    readonly Dictionary<INamedTypeSymbol, Func> enumTexts = new(SymbolEqualityComparer.Default);
    readonly Dictionary<string, Func> imports = new(StringComparer.Ordinal);
    readonly List<(string name, Func f)> exports = new();
    internal readonly Types Types = new();
    internal Memory Memory;
    internal List<Instance> World;
    internal string WorldPath;
    internal bool Delayed; // whether a script sends an event for later (ADR 0300)
    internal int SaidFull; // the address of the word that says the full queue was logged

    // The library's sources, for whoever wants to compile the same with .NET.
    public static IEnumerable<(string Path, string Text)> Library()
    {
        var a = typeof(Compiler).Assembly;
        foreach (var name in a.GetManifestResourceNames().OrderBy(x => x, StringComparer.Ordinal))
        {
            if (!name.StartsWith("library/", StringComparison.Ordinal)) continue;
            using var r = new StreamReader(a.GetManifestResourceStream(name));
            yield return (name, r.ReadToEnd());
        }
    }

    public static Output Compile(IEnumerable<(string Path, string Text)> scripts, string worldPath, string worldJson, bool exportPure = false)
    {
        var c = new Compiler();
        c.Load(scripts);
        var errors = new Errors();
        foreach (var d in c.comp.GetDiagnostics())
            if (d.Severity == DiagnosticSeverity.Error) errors.Add(d.Location, d.Id + ": " + d.GetMessage(System.Globalization.CultureInfo.InvariantCulture));
        new Check(c, errors).Run();
        if (errors.Count > 0) return new Output(null, errors.Sorted(), Array.Empty<string>());
        try
        {
            var pure = c.Emit(worldPath, worldJson, exportPure, errors);
            if (errors.Count > 0) return new Output(null, errors.Sorted(), Array.Empty<string>());
            foreach (var f in c.funcs.Where(f => !f.Imported)) Optimize.Run(f);
            return new Output(Wasm.Write(c.funcs, c.exports, c.Memory.Finish()), Array.Empty<string>(), pure);
        }
        catch (CompileError e) { return new Output(null, new[] { e.Message }, Array.Empty<string>()); } // of world.json
    }

    void Load(IEnumerable<(string Path, string Text)> scripts)
    {
        var parse = new CSharpParseOptions(LanguageVersion.CSharp9, preprocessorSymbols: Symbols);
        var trees = new List<SyntaxTree>();
        void Add(string path, string text, Layer layer)
        {
            var t = CSharpSyntaxTree.ParseText(SourceText.From(text, System.Text.Encoding.UTF8), parse, path);
            trees.Add(t);
            layers[t] = layer;
        }
        // by path, so that the order the files were given in changes nothing
        foreach (var (path, text) in scripts.OrderBy(s => s.Path.Replace('\\', '/'), StringComparer.Ordinal)) Add(path, text, Layer.Script);
        foreach (var (path, text) in Library())
            Add(path, text, path.StartsWith("library/pure/") ? Layer.Pure : path.StartsWith("library/runtime/") ? Layer.Runtime : Layer.Extern);
        // .NET's own assemblies, for binding only: what a script may use of them is what the compiler knows.
        var refs = ((string)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES")).Split(Path.PathSeparator)
            .Where(p => Path.GetFileName(p).StartsWith("System.") || Path.GetFileName(p) is "mscorlib.dll" or "netstandard.dll")
            .OrderBy(x => x, StringComparer.Ordinal)
            .Select(p => MetadataReference.CreateFromFile(p));
        comp = CSharpCompilation.Create("world", trees, refs, new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
    }

    internal Layer? LayerOf(ISymbol s) =>
        s.DeclaringSyntaxReferences.Length > 0 ? layers[s.DeclaringSyntaxReferences[0].SyntaxTree] : null;

    // A class of the scripts, or UdonSharpBehaviour: a reference to a script object.
    internal bool IsScript(ITypeSymbol t) => t is { TypeKind: TypeKind.Class } && (LayerOf(t) == Layer.Script || IsBehaviour(t));

    // Whether this is a function of the module: one of a script or of the library, with a body.
    internal bool IsCompiled(IMethodSymbol m) => m != null && LayerOf(m.ContainingType) != null && LayerOf(m) != null
        && m.MethodKind != MethodKind.BuiltinOperator && !(m.MethodKind == MethodKind.Constructor && m.IsImplicitlyDeclared);

    internal IEnumerable<SyntaxTree> Trees(Layer layer) => comp.SyntaxTrees.Where(t => layers[t] == layer);
    internal SemanticModel Model(SyntaxNode n) => comp.GetSemanticModel(n.SyntaxTree);
    internal ITypeSymbol Special(SpecialType t) => comp.GetSpecialType(t);

    internal IEnumerable<INamedTypeSymbol> Declared(Layer layer) => Trees(layer)
        .SelectMany(t => t.GetRoot().DescendantNodes().OfType<BaseTypeDeclarationSyntax>()
            .Select(n => (INamedTypeSymbol)comp.GetSemanticModel(t).GetDeclaredSymbol(n)))
        .Distinct<INamedTypeSymbol>(SymbolEqualityComparer.Default);

    // The kinds GetComponent<T> looks for when T is an engine's component, else 0.
    internal int KindMask(ITypeSymbol t) => LayerOf(t) != Layer.Extern ? 0 : t.GetAttributes()
        .FirstOrDefault(a => a.AttributeClass.Name == "KindsAttribute")?.ConstructorArguments[0].Value as int? ?? 0;

    // What a GetComponent call looks for: its type argument, or its constant typeof; else null.
    internal static ITypeSymbol Sought(IInvocationOperation i) => i.TargetMethod.IsGenericMethod
        ? i.TargetMethod.TypeArguments[0] : (i.Arguments[0].Value as ITypeOfOperation)?.TypeOperand;

    // `(T)GetComponent(typeof(T))` or `as T` of a script class: the call is typed Component, but what it finds is a
    // script already, so the conversion does nothing.
    internal bool FoundScript(IConversionOperation v) =>
        v.Operand is IInvocationOperation { TargetMethod: { Name: "GetComponent", IsGenericMethod: false, Parameters.Length: 1 } } i
        && Sought(i) is { } t && IsScript(t) && IsScript(v.Type) && IsA(t, v.Type);

    // The number asset_kind gives an asset of type t, or 0 for a type that is no kind of asset.
    internal static int AssetNumber(ITypeSymbol t)
    {
        for (var b = t; b != null; b = b.BaseType)
            switch (b.ToDisplayString())
            {
                case "UnityEngine.Material": return 1;
                case "UnityEngine.Mesh": return 2;
                case "UnityEngine.Texture": return 3;
                case "UnityEngine.AudioClip": return 4;
            }
        return 0;
    }

    // Whether an engine object's handle says enough to tell if it is a t.
    internal bool IsTestable(ITypeSymbol t) => KindMask(t) != 0 || AssetNumber(t) != 0
        || t.ToDisplayString() is "UnityEngine.GameObject" or "UnityEngine.Transform" or "UnityEngine.Component";

    internal static bool IsTransform(ITypeSymbol t) => t.ToDisplayString() == "UnityEngine.Transform";

    // `parameter`: the full name of the one parameter's type, or null for none.
    internal static bool IsMessage(IMethodSymbol m, string name, string parameter = null) =>
        m.Name == name && m.MethodKind == MethodKind.Ordinary && !m.IsStatic && m.ReturnsVoid
        && (parameter == null ? m.Parameters.Length == 0 : m.Parameters.Length == 1 && m.Parameters[0].Type.ToDisplayString() == parameter);

    internal Func NewFunc(string name, byte[] p, byte[] r)
    {
        var f = new Func { Name = name, Params = p, Results = r };
        funcs.Add(f);
        return f;
    }

    internal Method Use(IMethodSymbol m)
    {
        m = m.OriginalDefinition;
        if (methods.TryGetValue(m, out var x)) return x;
        x = new Method { Symbol = m };
        var (p, r) = Signature(m, x);
        x.Func = NewFunc(m.ToDisplayString(), p, r);
        methods[m] = x;
        todo.Enqueue(x);
        return x;
    }

    // The Wasm types of m's parameters and results; x learns what comes back besides the value.
    (byte[] Params, byte[] Results) Signature(IMethodSymbol m, Method x)
    {
        var p = new List<byte>();
        var r = new List<byte>();
        bool ctor = m.MethodKind == MethodKind.Constructor;
        if (!m.IsStatic && !ctor) p.AddRange(Types.Vals(m.ContainingType));
        foreach (var a in m.Parameters)
        {
            p.AddRange(Types.Vals(a.Type));
            if (a.RefKind is RefKind.Ref or RefKind.Out) x.CopyOut.Add(a);
        }
        r.AddRange(Types.Vals(ctor ? m.ContainingType : m.ReturnType));
        if (!m.IsStatic && !ctor && Types.IsStruct(m.ContainingType) && Body.WritesThis(this, m))
        {
            x.ThisByRef = true;
            r.AddRange(Types.Vals(m.ContainingType));
        }
        foreach (var a in x.CopyOut) r.AddRange(Types.Vals(a.Type));
        return (p.ToArray(), r.ToArray());
    }

    // A function of the runtime layer.
    internal Func Runtime(string type, string name) => Use(comp.GetTypeByMetadataName("Civbb.Runtime." + type)
        .GetMembers(name).OfType<IMethodSymbol>().Single()).Func;

    // A method of UnityEngine.Host: text goes as address and length, everything else as its leaves.
    internal Func Import(IMethodSymbol m)
    {
        var name = (string)m.GetAttributes().Single(a => a.AttributeClass.Name == "ImportAttribute").ConstructorArguments[0].Value;
        if (imports.TryGetValue(name, out var f)) return f;
        var p = new List<byte>();
        foreach (var a in m.Parameters)
            p.AddRange(a.Type.SpecialType == SpecialType.System_String ? new[] { V.I32, V.I32 } : Types.Vals(a.Type));
        f = NewFunc(name, p.ToArray(), Types.Vals(m.ReturnType));
        f.Imported = true;
        return imports[name] = f;
    }

    internal Func HostImport(string name) => Import(comp.GetTypeByMetadataName("UnityEngine.Host").GetMembers(name).OfType<IMethodSymbol>().Single());

    // A struct's own ToString(), or null.
    internal IMethodSymbol TextMethod(ITypeSymbol t) => !Types.IsStruct(t) ? null : t.GetMembers("ToString")
        .OfType<IMethodSymbol>().FirstOrDefault(m => m.Parameters.Length == 0 && m.IsOverride && IsCompiled(m));

    internal bool Switches; // whether a script of the world has OnEnable or OnDisable (ADR 0301)
    Func switched;
    internal Func Switched()
    {
        if (switched != null) return switched;
        switched = NewFunc("switched", Array.Empty<byte>(), Array.Empty<byte>());
        new Body(this, new Method { Func = switched }).Switched();
        return switched;
    }

    // The function that gives the text of a value of the enum t.
    internal Func EnumText(INamedTypeSymbol t)
    {
        if (enumTexts.TryGetValue(t, out var f)) return f;
        f = enumTexts[t] = NewFunc("text of " + t.ToDisplayString(), Types.Vals(t), new[] { V.I32 });
        new Body(this, new Method { Func = f }).EnumName(t);
        return f;
    }

    internal int FieldOffset(IFieldSymbol f) => offsets[f.OriginalDefinition];

    // A script object: entry, the GameObject's number, then the fields.
    internal (int type, int size) Object(INamedTypeSymbol t) => Object(ScriptFields(t), Numbers(t).First);

    (int type, int size) Object(IEnumerable<IFieldSymbol> fields, int number)
    {
        int size = 8;
        var refs = new List<int>();
        foreach (var f in fields)
        {
            offsets[f] = size;
            refs.AddRange(Types.Refs(f.Type).Select(o => size + o));
            size += Types.Size(f.Type);
        }
        size = (size + 3) & ~3;
        return (Memory.TypeEntry(0, size, number, refs), size);
    }

    internal int ArrayType(IArrayTypeSymbol t) =>
        Memory.TypeEntry(Types.Size(t.ElementType), 0, Kind(t), Types.Refs(t.ElementType).ToList());

    // What is no script has a class number below 0: a string -1, every array type and boxed type the next free one.
    readonly Dictionary<ITypeSymbol, int> kinds = new(SymbolEqualityComparer.Default);

    internal int Kind(ITypeSymbol t)
    {
        if (t.SpecialType == SpecialType.System_String) return Memory.StringKind;
        if (!kinds.TryGetValue(t, out var k)) kinds[t] = k = Memory.StringKind - 1 - kinds.Count;
        return k;
    }

    internal IEnumerable<(ITypeSymbol Type, int Number)> Kinds() => kinds.Select(k => (k.Key, k.Value)).ToList();

    // Whether the text of a value of type t, out of a box, is more than the type's name.
    internal bool HasText(ITypeSymbol t) => Formats.Number(t.SpecialType) || TextMethod(t) != null
        || t.TypeKind == TypeKind.Enum || t.SpecialType is SpecialType.System_Char or SpecialType.System_Boolean;

    // The function that gives the text of any object. Its body comes last, when all kinds of objects are known.
    Func objectText;
    internal Func ObjectText() => objectText ??= NewFunc("text of object", new[] { V.I32 }, new[] { V.I32 });

    // A value type as an object: the entry, then the value. An engine object is its number.
    internal (int type, int size) Box(ITypeSymbol t)
    {
        int size = (4 + Types.Size(t) + 3) & ~3;
        return (Memory.TypeEntry(0, size, Kind(t), Types.Refs(t).Select(o => 4 + o).ToList()), size);
    }

    static void Guard(Errors errors, Action a)
    {
        try { a(); }
        catch (CompileError e) { errors.Add(e); }
    }

    List<string> Emit(string worldPath, string worldJson, bool exportPure, Errors errors)
    {
        var classes = Declared(Layer.Script).Where(t => t.TypeKind == TypeKind.Class).ToList();
        var scripts = classes.Where(t => !t.IsStatic).ToList();
        WorldPath = worldPath;
        World = ScriptCompiler.World.Read(worldPath, worldJson, scripts);
        Switches = World.Any(i => Body.Message(i, "OnEnable") != null || Body.Message(i, "OnDisable") != null);
        // known before any body is: the queue has a root, and update runs what is due
        Delayed = Trees(Layer.Script).Any(t => t.GetRoot().DescendantNodes().OfType<IdentifierNameSyntax>()
            .Any(n => n.Identifier.ValueText.StartsWith("SendCustomEventDelayed", StringComparison.Ordinal)));
        Memory = new Memory(World.Count + (Delayed ? 2 : 1)); // after the instances the statics' object, then the queue
        if (Delayed) SaidFull = Memory.Word();
        Number(scripts);
        var layouts = scripts.ToDictionary(t => t, t => Object(t), (IEqualityComparer<INamedTypeSymbol>)SymbolEqualityComparer.Default);

        // all static fields, of whatever type declares them, lie in one object, in the order their initialisers run in
        var statics = Declared(Layer.Script).SelectMany(t => t.GetMembers().OfType<IFieldSymbol>().Where(f => f.IsStatic && !f.IsConst)).ToList();
        var shared = Object(statics, 0);

        // every function of every script and static class, used or not, so that all of them are checked
        foreach (var t in classes)
            foreach (var m in t.GetMembers().OfType<IMethodSymbol>().Where(m => !m.IsImplicitlyDeclared && !m.IsAbstract
                && m.MethodKind is MethodKind.Ordinary or MethodKind.PropertyGet or MethodKind.PropertySet))
                Use(m);

        var start = NewFunc("start", Array.Empty<byte>(), Array.Empty<byte>());
        var update = NewFunc("update", Array.Empty<byte>(), Array.Empty<byte>());
        exports.Add(("start", start));
        exports.Add(("update", update));
        Guard(errors, () => new Body(this, new Method { Func = start }).Start(layouts, statics, shared, a => Guard(errors, a)));
        Guard(errors, () => new Body(this, new Method { Func = update }).Update());
        if (World.Any(i => Body.Events.Any(e => Body.Message(i, e) != null)))
        {
            var happened = NewFunc("event", new[] { V.I32, V.I32 }, Array.Empty<byte>());
            exports.Add(("event", happened));
            Guard(errors, () => new Body(this, new Method { Func = happened }).Event());
            var wants = NewFunc("wants", new[] { V.I32 }, new[] { V.I32 });
            exports.Add(("wants", wants));
            Guard(errors, () => new Body(this, new Method { Func = wants }).Wants());
        }
        if (World.Any(i => Body.PlayerEvents.Any(e => Body.PlayerMessage(i, e) != null)))
        {
            var played = NewFunc("player_event", new[] { V.I32, V.I32 }, Array.Empty<byte>());
            exports.Add(("player_event", played));
            Guard(errors, () => new Body(this, new Method { Func = played }).PlayerEvent());
        }

        var pure = new List<string>();
        if (exportPure)
            foreach (var t in Declared(Layer.Pure))
                foreach (var m in t.GetMembers().OfType<IMethodSymbol>().Where(m => IsCompiled(m) && !m.IsImplicitlyDeclared
                    && m.ReturnType.SpecialType != SpecialType.System_String))
                {
                    var name = ExportName(m);
                    exports.Add((name, Use(m).Func));
                    pure.Add(name);
                }

        void Drain()
        {
            while (todo.Count > 0)
            {
                var m = todo.Dequeue();
                Guard(errors, () => new Body(this, m).Emit());
            }
        }
        Drain();
        // only now is it known whether a script sends; what these call is compiled after them
        if (Networked || World.Any(i => Mode(i.Class) == ModeManual || SyncOf(i.Class) != 0
            || Body.PlayerMessage(i, "OnOwnershipTransferred") != null))
        {
            Syncing(errors);
            Drain();
        }
        if (objectText != null)
        {
            // a struct's own ToString may make kinds of objects that were not there before
            var seen = new HashSet<ITypeSymbol>(SymbolEqualityComparer.Default);
            for (bool more = true; more; Drain())
            {
                more = false;
                foreach (var (t, _) in Kinds())
                    if (seen.Add(t) && TextMethod(t) is { } own) { Use(own); more = true; }
            }
            Guard(errors, () => new Body(this, new Method { Func = objectText }).ObjectName());
            Drain(); // what the numbers' texts need
        }
        return pure;
    }

    // Namespace.Type.Method(Namespace.Type,...) as reflection names them.
    static string ExportName(IMethodSymbol m)
    {
        static string Name(ITypeSymbol t) => t.ContainingNamespace.ToDisplayString() + "." + t.MetadataName;
        return Name(m.ContainingType) + "." + m.MetadataName + "("
            + string.Join(",", m.Parameters.Select(p => Name(p.Type) + (p.RefKind == RefKind.None ? "" : "&"))) + ")";
    }
}

// Every error once, as `file(line,col): error: what`.
sealed class Errors
{
    readonly Dictionary<string, (string file, int line, int col)> all = new(StringComparer.Ordinal);
    public int Count => all.Count;

    public void Add(Location at, string what) => Add(CompileError.At(at, what));
    public void Add(CompileError e) => all[e.Message] = (e.File, e.Line, e.Column);

    public List<string> Sorted() => all.OrderBy(e => e.Value.file, StringComparer.Ordinal).ThenBy(e => e.Value.line)
        .ThenBy(e => e.Value.col).ThenBy(e => e.Key, StringComparer.Ordinal).Select(e => e.Key).ToList();
}
