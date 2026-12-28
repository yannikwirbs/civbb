// How C# types lie on the Wasm stack and in linear memory.
using Microsoft.CodeAnalysis;

namespace Civbb.ScriptCompiler;

// One scalar of a value. Ref: an address in the module's own heap, which the collector follows; a handle is not one.
readonly record struct Leaf(byte T, int Size, bool Signed, bool Ref = false)
{
    public byte LoadOp => T == V.F32 ? (byte)0x2A : T == V.F64 ? (byte)0x2B : T == V.I64 ? (byte)0x29
        : Size == 1 ? (byte)(Signed ? 0x2C : 0x2D) : Size == 2 ? (byte)(Signed ? 0x2E : 0x2F) : (byte)0x28;
    public byte StoreOp => T == V.F32 ? (byte)0x38 : T == V.F64 ? (byte)0x39 : T == V.I64 ? (byte)0x37
        : Size == 1 ? (byte)0x3A : Size == 2 ? (byte)0x3B : (byte)0x36;
}

sealed class Types
{
    readonly Dictionary<ITypeSymbol, Leaf[]> cache = new(SymbolEqualityComparer.Default);

    public static bool IsStruct(ITypeSymbol t) => t.TypeKind == TypeKind.Struct && t.SpecialType == SpecialType.None;
    public static ITypeSymbol Under(ITypeSymbol t) => t is INamedTypeSymbol { TypeKind: TypeKind.Enum } e ? e.EnumUnderlyingType : t;
    public static IEnumerable<IFieldSymbol> Fields(ITypeSymbol t) => t.GetMembers().OfType<IFieldSymbol>().Where(f => !f.IsStatic && !f.IsConst);

    // A class declared by our UnityEngine: a number of the host's, not an address.
    public static bool IsEngine(ITypeSymbol t)
    {
        for (var b = t; b != null; b = b.BaseType)
            if (b.Name == "Object" && b.ContainingNamespace?.Name == "UnityEngine") return !IsUdon(t);
        return false;
    }

    public static bool IsPlayer(ITypeSymbol t) =>
        t is { Name: "VRCPlayerApi", ContainingNamespace.Name: "SDKBase" };

    // A bare number of the host's, not an address: an engine object or a player (ADR 0295).
    public static bool IsHandle(ITypeSymbol t) => IsEngine(t) || IsPlayer(t);

    // An engine object that is no part of the scene: its number is the asset's (ADR 0291).
    public static bool IsAsset(ITypeSymbol t)
    {
        if (!IsEngine(t) || t.ToDisplayString() == "UnityEngine.Object") return false;
        for (var b = t; b != null; b = b.BaseType)
            if (b.ToDisplayString() is "UnityEngine.Component" or "UnityEngine.GameObject") return false;
        return true;
    }

    static bool IsUdon(ITypeSymbol t)
    {
        for (var b = t; b != null; b = b.BaseType)
            if (b.Name == "UdonSharpBehaviour" && b.ContainingNamespace?.Name == "UdonSharp") return true;
        return false;
    }

    public Leaf[] Of(ITypeSymbol t)
    {
        t = Under(t);
        switch (t.SpecialType)
        {
            case SpecialType.System_Void: return Array.Empty<Leaf>();
            case SpecialType.System_Boolean: return new Leaf[] { new(V.I32, 1, false) };
            case SpecialType.System_SByte: return new Leaf[] { new(V.I32, 1, true) };
            case SpecialType.System_Byte: return new Leaf[] { new(V.I32, 1, false) };
            case SpecialType.System_Int16: return new Leaf[] { new(V.I32, 2, true) };
            case SpecialType.System_UInt16:
            case SpecialType.System_Char: return new Leaf[] { new(V.I32, 2, false) };
            case SpecialType.System_Int32: return new Leaf[] { new(V.I32, 4, true) };
            case SpecialType.System_UInt32: return new Leaf[] { new(V.I32, 4, false) };
            case SpecialType.System_Int64: return new Leaf[] { new(V.I64, 8, true) };
            case SpecialType.System_UInt64: return new Leaf[] { new(V.I64, 8, false) };
            case SpecialType.System_Single: return new Leaf[] { new(V.F32, 4, true) };
            case SpecialType.System_Double: return new Leaf[] { new(V.F64, 8, true) };
            case SpecialType.System_Decimal: throw new InvalidOperationException("decimal");
        }
        if (!IsStruct(t)) return new Leaf[] { new(V.I32, 4, false, !IsHandle(t)) };
        if (!cache.TryGetValue(t, out var l)) cache[t] = l = Fields(t).SelectMany(f => Of(f.Type)).ToArray();
        return l;
    }

    public int Size(ITypeSymbol t) => Of(t).Sum(l => l.Size);
    public byte[] Vals(ITypeSymbol t) => Of(t).Select(l => l.T).ToArray();

    // Byte offsets, within a value of type t, of the addresses in it.
    public IEnumerable<int> Refs(ITypeSymbol t)
    {
        int off = 0;
        foreach (var l in Of(t))
        {
            if (l.Ref) yield return off;
            off += l.Size;
        }
    }

    // Position of a struct's field in the flattened value: first leaf and byte offset.
    public (int leaf, int offset) Within(ITypeSymbol s, IFieldSymbol field)
    {
        int leaf = 0, off = 0;
        foreach (var f in Fields(s))
        {
            if (SymbolEqualityComparer.Default.Equals(f, field)) return (leaf, off);
            leaf += Of(f.Type).Length;
            off += Size(f.Type);
        }
        throw new InvalidOperationException("field " + field.Name);
    }
}
