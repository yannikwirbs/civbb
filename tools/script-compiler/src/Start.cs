// The two exports: start makes the instances, gives them their values and calls every Start; update calls every Update.
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    static int Root(int i) => Memory.Roots + 4 * i;

    // Pushes the address of instance i.
    void Instance(int i) { f.I32(Root(i)); f.Load32(); }

    public void Start(Dictionary<INamedTypeSymbol, (int type, int size)> layouts, Action<Action> guard)
    {
        for (int i = 0; i < world.Count; i++)
        {
            var (type, size) = layouts[world[i].Class];
            f.I32(Root(i));
            f.I32(type); f.I32(size);
            f.Call(c.Runtime("Heap", "Object"));
            f.Store32();
            Instance(i); f.I32(world[i].Object); f.Store32(4);
        }
        for (int i = 0; i < world.Count; i++)
        {
            int self = f.Local(V.I32);
            Instance(i); f.Set(self);
            var fields = Compiler.ScriptFields(world[i].Class).ToList();
            // initialisers of a class before those of its base, as C# runs them
            foreach (var field in Compiler.Chain(world[i].Class).SelectMany(Types.Fields))
            {
                if (Initializer(field) is not { } init) continue;
                guard(() =>
                {
                    if (c.Model(init).GetOperation(init) is not ISymbolInitializerOperation fi) throw CompileError.At(init.GetLocation(), "initializer not bound");
                    var place = new MemPlace(this, field.Type, self, c.FieldOffset(field));
                    place.BeginStore();
                    Expr(fi.Value);
                    place.EndStore();
                });
            }
            var script = world[i].Class.Name;
            foreach (var (name, value) in world[i].Fields.OrderBy(p => p.Key, StringComparer.Ordinal))
                guard(() =>
                {
                    var field = fields.LastOrDefault(x => x.Name == name); // a derived class hides
                    if (field == null || !ScriptCompiler.World.Serialized(field))
                        throw ScriptCompiler.World.Fail(worldPath, $"{script} has no inspector field {name}");
                    Value(field.Type, self, c.FieldOffset(field), value, script + "." + name);
                });
            // an array in the inspector is never null
            foreach (var field in fields.Where(x => x.Type is IArrayTypeSymbol && ScriptCompiler.World.Serialized(x)))
            {
                f.Get(self); f.Load32(c.FieldOffset(field)); f.Op(0x45);
                Open(0x04);
                f.Get(self);
                NewArray((IArrayTypeSymbol)field.Type, () => f.I32(0));
                f.Store32(c.FieldOffset(field));
                End();
            }
        }
        Messages("Start");
        f.Call(c.Runtime("Heap", "Collect"));
    }

    // The initialiser of a field, or of the property it backs.
    static EqualsValueClauseSyntax Initializer(IFieldSymbol field) =>
        (field.AssociatedSymbol ?? field).DeclaringSyntaxReferences.FirstOrDefault()?.GetSyntax() switch
        {
            VariableDeclaratorSyntax v => v.Initializer,
            PropertyDeclarationSyntax p => p.Initializer,
            _ => null
        };

    public void Update()
    {
        Messages("Update");
        f.Call(c.Runtime("Heap", "Collect"));
    }

    void Messages(string name)
    {
        for (int i = 0; i < world.Count; i++)
        {
            // the most derived one, private ones too, and only that one
            var m = Compiler.Chain(world[i].Class).SelectMany(t => t.GetMembers(name)).OfType<IMethodSymbol>()
                .FirstOrDefault(m => Compiler.IsMessage(m, name));
            if (m == null) continue;
            Instance(i);
            f.Call(c.Use(m).Func);
        }
    }

    // Stores an inspector value of type t at the address in `at` plus offset.
    void Value(ITypeSymbol t, int at, int offset, JsonElement v, string what)
    {
        CompileError Bad() => ScriptCompiler.World.Fail(worldPath, $"{what}: {v.GetRawText()} is no {t.ToDisplayString()}");
        try
        {
            if (Types.IsStruct(t))
            {
                if (v.ValueKind != JsonValueKind.Object) throw Bad();
                foreach (var p in v.EnumerateObject())
                {
                    var field = Types.Fields(t).FirstOrDefault(x => x.Name == p.Name) ?? throw Bad();
                    Value(field.Type, at, offset + c.Types.Within(t, field).offset, p.Value, what + "." + p.Name);
                }
                return;
            }
            if (v.ValueKind == JsonValueKind.Null)
            {
                if (c.Types.Of(t)[0].T != V.I32 || Types.Under(t).SpecialType is not (SpecialType.None or SpecialType.System_String)
                    && t is not IArrayTypeSymbol) throw Bad();
                return; // memory is zero, or the initialiser's value stays only when nothing is said
            }
            var leaf = c.Types.Of(t)[0];
            f.Get(at);
            if (t is IArrayTypeSymbol array)
            {
                if (v.ValueKind != JsonValueKind.Array) throw Bad();
                NewArray(array, () => f.I32(v.GetArrayLength()));
                int a = f.Local(V.I32);
                f.Tee(a);
                f.Store32(offset);
                int size = c.Types.Size(array.ElementType), k = 0;
                foreach (var e in v.EnumerateArray())
                    Value(array.ElementType, a, 8 + size * k++, e, $"{what}[{k - 1}]");
                return;
            }
            switch (Types.Under(t).SpecialType)
            {
                case SpecialType.System_Boolean: f.I32(v.GetBoolean() ? 1 : 0); break;
                case SpecialType.System_SByte: f.I32(v.GetSByte()); break;
                case SpecialType.System_Byte: f.I32(v.GetByte()); break;
                case SpecialType.System_Int16: f.I32(v.GetInt16()); break;
                case SpecialType.System_UInt16: f.I32(v.GetUInt16()); break;
                case SpecialType.System_Char:
                    var s = v.GetString();
                    if (s.Length != 1) throw Bad();
                    f.I32(s[0]);
                    break;
                case SpecialType.System_Int32: f.I32(v.GetInt32()); break;
                case SpecialType.System_UInt32: f.I32(unchecked((int)v.GetUInt32())); break;
                case SpecialType.System_Int64: f.I64(v.GetInt64()); break;
                case SpecialType.System_UInt64: f.I64(unchecked((long)v.GetUInt64())); break;
                case SpecialType.System_Single: f.F32((float)v.GetDouble()); break;
                case SpecialType.System_String: f.I32(c.Memory.String(v.GetString())); break;
                default:
                    if (Types.IsEngine(t)) f.I32(v.GetProperty("object").GetInt32());
                    else
                    {
                        int k = v.GetProperty("script").GetInt32();
                        if (k < 0 || k >= world.Count || !Compiler.IsA(world[k].Class, t)) throw Bad();
                        Instance(k);
                    }
                    break;
            }
            f.Load(leaf.StoreOp, offset);
        }
        catch (Exception e) when (e is InvalidOperationException or FormatException or KeyNotFoundException) { throw Bad(); }
    }
}
