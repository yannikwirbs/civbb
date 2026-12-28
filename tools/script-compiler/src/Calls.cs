// Invocations, properties and constructors: our own functions, instructions and imports.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    // The arguments of an operator are on the stack.
    void CallStatic(IOperation at, IMethodSymbol s)
    {
        if (!c.IsCompiled(s)) throw Fail(at, "operator " + s.ToDisplayString());
        var x = c.Use(s);
        if (x.CopyOut.Count > 0) throw Fail(at, "ref operator");
        f.Call(x.Func);
    }

    static void InOrder(IInvocationOperation i)
    {
        for (int k = 0; k < i.Arguments.Length; k++)
            if (i.Arguments[k].Parameter.Ordinal != k) throw Fail(i, "named arguments out of order");
    }

    void Invoke(IInvocationOperation i)
    {
        var s = i.TargetMethod;
        var owner = s.ContainingType;
        var name = owner.ToDisplayString();
        InOrder(i);
        if (name == "Civbb.Runtime.Intrinsics") { Intrinsic(i); return; }
        if (name == "UnityEngine.Host") { HostCall(i); return; }
        if (name is "UnityEngine.Component" or "UnityEngine.GameObject" && s.Name == "GetComponent") { GetComponent(i); return; }
        if (c.IsCompiled(s)) { Own(i); return; }
        if (name == "System.Math") { MathCall(i); return; }
        if (name == "System.Convert" && s.Name is "ToBase64String" or "FromBase64String") { Base64(i); return; }
        if (owner.SpecialType == SpecialType.System_String && s.Name == "Equals"
            && s.Parameters.All(p => p.Type.SpecialType == SpecialType.System_String))
        {
            if (i.Instance != null) f.Get(Address(i.Instance));
            foreach (var a in i.Arguments) Expr(a.Value);
            f.Call(c.Runtime("Strings", "Equal"));
            return;
        }
        if (owner.SpecialType == SpecialType.System_String && s.Name == "Format") { StringFormat(i); return; }
        if (c.Member(s) is { } member)
        {
            if (i.Instance != null) f.Get(Address(i.Instance));
            foreach (var a in i.Arguments) Expr(a.Value);
            f.Call(c.Use(member).Func);
            return;
        }
        if (Compiler.ArrayCopy(s)) { ArrayCopy(i); return; }
        if (Compiler.ArraySearch(s)) { ArraySearch(i); return; }
        if (s.Name == "ToString" && i.Instance != null)
        {
            var t = i.Instance.Type;
            if (t.SpecialType == SpecialType.System_String) { f.Get(Address(i.Instance)); return; }
            if (t.SpecialType == SpecialType.System_Object) { f.Get(Address(i.Instance)); ToText(i, t); return; }
            Expr(i.Instance);
            ToText(i, t, i.Arguments.Length > 0 ? (string)i.Arguments[0].Value.ConstantValue.Value : null);
            return;
        }
        throw Fail(i, name + "." + s.Name);
    }

    // library/runtime/Arrays.cs; Check has seen that both arrays are of one type.
    void ArrayCopy(IInvocationOperation i)
    {
        var s = i.TargetMethod;
        var at = Compiler.CopiedArray(s.Name == "CopyTo" ? i.Instance : i.Arguments[0].Value);
        if (s.Name == "CopyTo")
        {
            int from = Address(Compiler.Unconverted(i.Instance));
            f.Get(from); f.I32(0);
            f.Get(Address(Compiler.Unconverted(i.Arguments[0].Value)));
            Expr(i.Arguments[1].Value);
            f.Get(from); f.Load32(4);
        }
        else
            foreach (var a in i.Arguments)
            {
                if (a.Parameter.Type.SpecialType == SpecialType.System_Int32) { Expr(a.Value); continue; }
                f.Get(Address(Compiler.Unconverted(a.Value)));
            }
        f.I32(c.Types.Size(at.ElementType));
        f.Call(c.Runtime("Arrays", s.Name != "CopyTo" && i.Arguments.Length == 3 ? "CopyFirst" : "Copy"));
        f.Op(0x45);
        Open(0x04);
        Trap(i, "index out of range");
        End();
    }

    // Array.IndexOf; Check has seen that the elements can be compared.
    void ArraySearch(IInvocationOperation i)
    {
        var type = i.TargetMethod.TypeArguments[0];
        var args = i.Arguments;
        int array = Address(args[0].Value), start = f.Local(V.I32);
        f.Get(array);
        Expr(args[1].Value);
        if (args.Length > 2) Expr(args[2].Value);
        else f.I32(0);
        f.Tee(start);
        if (args.Length > 3) Expr(args[3].Value);
        else { f.Get(array); f.Load32(4); f.Get(start); f.Op(0x6B); }
        bool text = type.SpecialType == SpecialType.System_String;
        if (!text) f.I32(c.Types.Size(type));
        f.Call(c.Runtime("Arrays", text ? "IndexOfText" : "IndexOf"));
    }

    // library/runtime/Base64.cs; where .NET throws, the module ends.
    void Base64(IInvocationOperation i)
    {
        bool from = i.TargetMethod.Name == "FromBase64String";
        f.Get(Address(i.Arguments[0].Value));
        f.Call(c.Runtime("Base64", from ? "From" : "To"));
        if (!from) return;
        int data = f.Local(V.I32);
        f.Tee(data); f.Op(0x45);
        Open(0x04);
        Trap(i, "not base64");
        End();
        f.Get(data);
    }

    void Intrinsic(IInvocationOperation i)
    {
        foreach (var a in i.Arguments) Expr(a.Value);
        switch (i.TargetMethod.Name)
        {
            case "Load": f.Load32(); break;
            case "Load16": f.Load(0x2F, 0); break;
            case "Store": f.Store32(); break;
            case "Store16": f.Load(0x3B, 0); break;
            case "Copy": f.Op(0xFC, 10); break;
            case "Fill": f.Op(0xFC, 11); break;
            case "MemorySize": f.Op(0x3F); break;
            case "Grow": f.Op(0x40); break;
            case "Trap": f.Op(0x00); break;
            case "Bits": f.Op(0xBC); break;
            case "Float": f.Op(0xBE); break;
            case "Address" or "String": break; // a string is its address
            default: throw Fail(i, "intrinsic");
        }
    }

    void HostCall(IInvocationOperation i)
    {
        if (i.TargetMethod.Name == "GetText")
        {
            foreach (var a in i.Arguments) Expr(a.Value);
            f.Call(c.Runtime("Strings", "FromHost"));
            return;
        }
        if (i.TargetMethod.Name is "GetPlayerName" or "Number")
        {
            foreach (var a in i.Arguments) Expr(a.Value);
            if (i.TargetMethod.Name == "GetPlayerName") f.Call(c.Runtime("Strings", "PlayerName"));
            return; // a player's number is its reference
        }
        if (i.TargetMethod.Name is "RequestSerialization" or "SendNetwork")
        {
            foreach (var a in i.Arguments) Expr(a.Value);
            f.Call(c.Runtime("Sync", i.TargetMethod.Name == "SendNetwork" ? "Send" : "Request"));
            c.Networked = true;
            return;
        }
        if (i.TargetMethod.Name is "Delay" or "DelayFrames")
        {
            f.I32(Queue); f.I32(c.Memory.TypeEntry(0, 24, 0, new[] { 4, 8, 12 })); f.I32(c.SaidFull); // library/runtime/Later.cs
            foreach (var a in i.Arguments) Expr(a.Value);
            f.Call(c.Runtime("Later", i.TargetMethod.Name == "Delay" ? "Seconds" : "Frames"));
            return;
        }
        if (i.TargetMethod.Name == "Send")
        {
            foreach (var a in i.Arguments) Expr(a.Value);
            f.Call(c.CustomEvent());
            return;
        }
        foreach (var a in i.Arguments)
        {
            Expr(a.Value);
            if (a.Parameter.Type.SpecialType != SpecialType.System_String) continue;
            // address of the units and their number; of null both come from the zeros at address 0
            int t = f.Local(V.I32);
            f.Tee(t); f.I32(8); f.Op(0x6A); f.Get(t); f.Load32(4);
        }
        f.Call(c.Import(i.TargetMethod));
        if (c.Switches && i.TargetMethod.Name == "SetActive") f.Call(c.Switched());
    }

    void MathCall(IInvocationOperation i)
    {
        var s = i.TargetMethod;
        var p = s.Parameters.Length > 0 ? s.Parameters[0].Type.SpecialType : SpecialType.None;
        byte op = (s.Name, p) switch
        {
            ("Abs", SpecialType.System_Single) => 0x8B,
            ("Abs", SpecialType.System_Double) => 0x99,
            ("Ceiling", SpecialType.System_Double) => 0x9B,
            ("Floor", SpecialType.System_Double) => 0x9C,
            ("Truncate", SpecialType.System_Double) => 0x9D,
            ("Round", SpecialType.System_Double) when s.Parameters.Length == 1 => 0x9E,
            ("Sqrt", SpecialType.System_Double) => 0x9F,
            _ => 0
        };
        var import = s.Name switch
        {
            "Sin" or "Cos" or "Tan" or "Asin" or "Acos" or "Atan" or "Atan2" or "Exp" or "Log10" or "Pow" => s.Name,
            "Log" when s.Parameters.Length == 1 => "Log_",
            _ => null
        };
        if (op == 0 && import == null) throw Fail(i, "Math." + s.Name);
        foreach (var a in i.Arguments) Expr(a.Value);
        if (op != 0) f.Op(op);
        else f.Call(c.HostImport(import));
    }

    // Of a script type: the one on the same object, or null, by a search of the instances, which are all known.
    // Of an engine type: the object, if it has such a component.
    void GetComponent(IInvocationOperation i)
    {
        var t = Compiler.Sought(i);
        int mask = c.KindMask(t);
        if (!c.IsScript(t) && mask == 0 && !Compiler.IsTransform(t)) throw Fail(i, "GetComponent of an engine type");
        int of = Handle(i.Instance);
        if (!c.IsScript(t))
        {
            f.Get(of);
            if (mask == 0) return;
            f.I32(mask); f.Call(c.HostImport("FindComponent"));
            return;
        }
        int found = f.Local(V.I32);
        f.I32(0); f.Set(found);
        for (int k = world.Count - 1; k >= 0; k--)
        {
            if (!Compiler.IsA(world[k].Class, t) || world[k].Object == 0) continue;
            f.Get(of); f.I32(world[k].Object); f.Op(0x46);
            Open(0x04);
            Instance(k); f.Set(found);
            End();
        }
        f.Get(found);
    }

    // The object's number, checked, in a local: a script stands for its GameObject.
    int Handle(IOperation instance)
    {
        var bare = Bare(instance);
        if (!c.IsScript(bare.Type)) return Address(bare);
        int a = Address(bare), h = f.Local(V.I32);
        f.Get(a); f.Load32(4); f.Set(h);
        return h;
    }

    // A call of a function we compile: script methods and the library.
    void Own(IInvocationOperation i)
    {
        // IsVirtual of the call is false for base.M()
        bool chosen = i.IsVirtual && c.Overridable(i.TargetMethod);
        var x = chosen ? null : c.Use(i.TargetMethod);
        var owner = i.TargetMethod.ContainingType;
        Place receiver = null;
        if (i.Instance != null)
        {
            if (!Types.IsStruct(owner)) f.Get(Address(i.Instance));
            // a property gives a copy, which is not written back
            else if (x.ThisByRef && i.Instance is not (IFieldReferenceOperation { Field.IsReadOnly: true } or IPropertyReferenceOperation)
                && (receiver = TryPlace(i.Instance)) != null) receiver.Load();
            else Expr(i.Instance);
        }
        var back = new List<(IParameterSymbol p, Place place)>();
        foreach (var a in i.Arguments)
        {
            if (a.Parameter.RefKind is RefKind.Ref or RefKind.Out)
            {
                if (a.Value is IDiscardOperation) back.Add((a.Parameter, null));
                else if (a.Value is IDeclarationExpressionOperation { Expression: ILocalReferenceOperation l })
                    back.Add((a.Parameter, new LocalPlace(this, l.Type, vars[l.Local] = Temps(c.Types.Vals(l.Type)))));
                else
                {
                    var place = PlaceOf(a.Value);
                    back.Add((a.Parameter, place));
                    if (a.Parameter.RefKind == RefKind.Out) Zeros(a.Parameter.Type); else place.Load();
                    continue;
                }
                Zeros(a.Parameter.Type);
            }
            else Expr(a.Value);
        }
        f.Call(chosen ? c.Virtual(i.TargetMethod) : x.Func);
        // results: the value, then `this`, then the ref and out parameters
        var stored = new List<(Place, int[])>();
        for (int k = back.Count - 1; k >= 0; k--) stored.Add((back[k].place, Stash(back[k].p.Type)));
        if (x is { ThisByRef: true }) stored.Add((receiver, Stash(owner)));
        foreach (var (place, temps) in stored)
        {
            if (place == null) continue;
            place.BeginStore();
            Gets(temps);
            place.EndStore();
        }
    }

    void PropertyLoad(IPropertyReferenceOperation p)
    {
        var prop = p.Property;
        var type = prop.ContainingType;
        if (type.SpecialType == SpecialType.System_Array && prop.Name == "Length")
        {
            f.Get(Address(p.Instance)); f.Load32(4);
            return;
        }
        if (type.SpecialType == SpecialType.System_String)
        {
            int s = Address(p.Instance);
            if (prop.Name == "Length") { f.Get(s); f.Load32(4); return; }
            if (!prop.IsIndexer) throw Fail(p, "string." + prop.Name);
            int keep = f.Local(V.I32);
            f.Get(s); f.Set(keep);
            int i = Index(p, p.Arguments[0].Value, keep);
            f.Get(i); f.I32(2); f.Op(0x6C); f.Get(keep); f.Op(0x6A); f.Load(0x2F, 8);
            return;
        }
        // A GameObject, its Transform and its components are one number.
        if (p.Instance != null && type.ContainingNamespace.Name == "UnityEngine" && type.Name is "Component" or "GameObject"
            && prop.Name is "gameObject" or "transform")
        {
            f.Get(Handle(p.Instance));
            return;
        }
        var get = Accessor(prop, get: true);
        if (!c.IsCompiled(get)) throw Fail(p, type.ToDisplayString() + "." + prop.Name);
        bool chosen = Chosen(p, get);
        if (!chosen && c.Use(get).ThisByRef) throw Fail(p, "property that writes this");
        if (p.Instance != null) { if (Types.IsStruct(type)) Expr(p.Instance); else f.Get(Address(p.Instance)); }
        foreach (var a in p.Arguments) Expr(a.Value);
        f.Call(chosen ? c.Virtual(get) : c.Use(get).Func);
    }

    // An override may declare only one of the two: the other is that of what it overrides.
    static IMethodSymbol Accessor(IPropertySymbol p, bool get)
    {
        for (; p != null; p = p.OverriddenProperty)
            if ((get ? p.GetMethod : p.SetMethod) is { } m) return m;
        return null;
    }

    // Whether an accessor is chosen by the class at run time: not for base.P.
    bool Chosen(IPropertyReferenceOperation p, IMethodSymbol accessor) => c.Overridable(accessor)
        && !(p.Instance is IInstanceReferenceOperation && p.Syntax is MemberAccessExpressionSyntax { Expression: BaseExpressionSyntax });

    void Create(IObjectCreationOperation n)
    {
        var s = n.Constructor;
        if (n.Initializer != null) throw Fail(n, "object initializer");
        if (c.IsScript(n.Type)) throw Fail(n, "new of a script class");
        if (Types.IsStruct(n.Type) && s.IsImplicitlyDeclared) { Zeros(n.Type); return; }
        if (!c.IsCompiled(s)) throw Fail(n, "new " + n.Type.ToDisplayString());
        for (int k = 0; k < n.Arguments.Length; k++)
        {
            var a = n.Arguments[k];
            if (a.Parameter.Ordinal != k) throw Fail(n, "named arguments out of order");
            if (a.Parameter.RefKind is RefKind.Ref or RefKind.Out) throw Fail(n, "ref constructor argument");
            Expr(a.Value);
        }
        f.Call(c.Use(s).Func);
    }
}

sealed partial class Compiler
{
    // The method of library/runtime that does what a method of one of .NET's types does: of the same name and
    // parameter types, an instance's value as the first. Null when there is none.
    internal IMethodSymbol Member(IMethodSymbol m)
    {
        var type = m.ContainingType.SpecialType switch
        {
            SpecialType.System_String => "StringMembers",
            SpecialType.System_Single => "Floats",
            _ => null
        };
        if (type == null) return null;
        var want = m.Parameters.Select(p => p.Type);
        if (!m.IsStatic) want = want.Prepend(m.ContainingType);
        return comp.GetTypeByMetadataName("Civbb.Runtime." + type).GetMembers(m.Name).OfType<IMethodSymbol>()
            .FirstOrDefault(x => x.DeclaredAccessibility == Accessibility.Public
                && x.Parameters.Select(p => p.Type).SequenceEqual(want, SymbolEqualityComparer.Default));
    }

    // Array.Copy(from, to, count), it or ConstrainedCopy with (from, fromIndex, to, toIndex, count), and from.CopyTo(to, index),
    // all with int indices.
    internal static bool ArrayCopy(IMethodSymbol m) => m.ContainingType.SpecialType == SpecialType.System_Array
        && (m.Name == "Copy" && m.Parameters.Length is 3 or 5 || m.Name == "ConstrainedCopy"
            || m.Name == "CopyTo" && m.Parameters.Length == 2)
        && m.Parameters.All(p => p.Type.SpecialType is SpecialType.System_Int32 or SpecialType.System_Array);

    // What an array was before it became a System.Array.
    internal static IOperation Unconverted(IOperation a) => a is IConversionOperation up ? up.Operand : a;

    // The type an array given to Array.Copy has, or null.
    internal static IArrayTypeSymbol CopiedArray(IOperation a) => Unconverted(a).Type as IArrayTypeSymbol is { Rank: 1 } t ? t : null;

    // Array.IndexOf<T>(array, value), with a start and with a count.
    internal static bool ArraySearch(IMethodSymbol m) => m.ContainingType.SpecialType == SpecialType.System_Array && m.Name == "IndexOf"
        && m.IsGenericMethod;

    // Whether Array.IndexOf can compare elements of this type: a string, or what is one i32.
    internal bool Searchable(ITypeSymbol t) => t.SpecialType == SpecialType.System_String
        || t.SpecialType != SpecialType.System_Object && t is not IArrayTypeSymbol
            && (t.TypeKind != TypeKind.Struct || t.SpecialType != SpecialType.None)
            && Types.Of(t) is var l && l.Length == 1 && l[0].T == V.I32;
}
