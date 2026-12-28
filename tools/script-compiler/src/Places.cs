// Places that can be read and written: locals, the module's memory and properties of the library.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    // Store: BeginStore, push the value, EndStore.
    abstract class Place
    {
        protected readonly Body B;
        public readonly ITypeSymbol Type;
        protected Place(Body b, ITypeSymbol type) { B = b; Type = type; }
        public abstract void Load();
        public virtual void BeginStore() { }
        public abstract void EndStore();
    }

    sealed class LocalPlace : Place
    {
        public readonly int[] L;
        public LocalPlace(Body b, ITypeSymbol type, int[] l) : base(b, type) => L = l;
        public override void Load() => B.Gets(L);
        public override void EndStore() => B.Sets(L);
    }

    sealed class MemPlace : Place
    {
        public readonly int Addr, Offset;
        public MemPlace(Body b, ITypeSymbol type, int addr, int offset) : base(b, type) { Addr = addr; Offset = offset; }
        Leaf[] Leaves => B.c.Types.Of(Type);
        public override void Load()
        {
            int o = Offset;
            foreach (var l in Leaves) { B.f.Get(Addr); B.f.Load(l.LoadOp, o); o += l.Size; }
        }
        public override void BeginStore() { if (Leaves.Length == 1) B.f.Get(Addr); }
        public override void EndStore()
        {
            var leaves = Leaves;
            if (leaves.Length == 1) { B.f.Load(leaves[0].StoreOp, Offset); return; }
            var t = B.Stash(Type);
            int o = Offset;
            for (int i = 0; i < leaves.Length; i++) { B.f.Get(Addr); B.f.Get(t[i]); B.f.Load(leaves[i].StoreOp, o); o += leaves[i].Size; }
        }
    }

    // A FieldChangeCallback field of another reference: what changes it is its property's setter, which is called while
    // the field still holds the old value; the field itself is not written here.
    sealed class CallbackPlace : Place
    {
        readonly MemPlace field;
        readonly IMethodSymbol set;
        public CallbackPlace(Body b, MemPlace field, IMethodSymbol set) : base(b, field.Type) { this.field = field; this.set = set; }
        public override void Load() => field.Load();
        public override void EndStore()
        {
            var value = B.Stash(Type);
            int leaf = 0, offset = field.Offset;
            B.Same(Type, field.Addr, value, ref leaf, ref offset);
            B.f.Op(0x45);
            B.Open(0x04);
            B.f.Get(field.Addr);
            B.Gets(value);
            B.f.Call(B.c.Overridable(set) ? B.c.Virtual(set) : B.c.Use(set).Func);
            B.End();
        }
    }

    // Pushes whether the value in the locals equals the one of type t in memory: leaf by leaf, strings by their text.
    void Same(ITypeSymbol t, int addr, int[] value, ref int leaf, ref int offset)
    {
        if (Types.IsStruct(t))
        {
            int n = 0;
            foreach (var field in Types.Fields(t))
            {
                Same(field.Type, addr, value, ref leaf, ref offset);
                if (n++ > 0) f.Op(0x71);
            }
            return;
        }
        var l = c.Types.Of(t)[0];
        f.Get(addr); f.Load(l.LoadOp, offset);
        f.Get(value[leaf]);
        if (t.SpecialType == SpecialType.System_String) f.Call(c.Runtime("Strings", "Equal"));
        else f.Op((byte)(l.T == V.I64 ? 0x51 : l.T == V.F32 ? 0x5B : l.T == V.F64 ? 0x61 : 0x46));
        leaf++;
        offset += l.Size;
    }

    sealed class PropertyPlace : Place
    {
        readonly int[] receiver;
        readonly IPropertyReferenceOperation p;
        public PropertyPlace(Body b, IPropertyReferenceOperation p, int[] receiver) : base(b, p.Type) { this.p = p; this.receiver = receiver; }
        void Call(bool get)
        {
            var m = Accessor(p.Property, get);
            B.f.Call(B.Chosen(p, m) ? B.c.Virtual(m) : B.c.Use(m).Func);
        }
        public override void Load() { B.Gets(receiver); Call(true); }
        public override void BeginStore() => B.Gets(receiver);
        public override void EndStore() => Call(false);
    }

    // The part of a struct place that is one field, or null.
    Place Sub(Place p, IFieldSymbol field)
    {
        var (leaf, off) = c.Types.Within(p.Type, field);
        int n = c.Types.Of(field.Type).Length;
        return p switch
        {
            LocalPlace l => new LocalPlace(this, field.Type, l.L[leaf..(leaf + n)]),
            MemPlace m => new MemPlace(this, field.Type, m.Addr, m.Offset + off),
            _ => null
        };
    }

    // The address or number of an object, in a local: traps when it is null.
    int Address(IOperation instance)
    {
        if (instance is IInstanceReferenceOperation) return self[0];
        Reference(instance);
        int t = f.Local(V.I32);
        f.Tee(t); f.Op(0x45);
        Open(0x04);
        Trap(instance, "null reference");
        End();
        return t;
    }

    Place Element(IArrayElementReferenceOperation e)
    {
        if (e.Indices.Length != 1 || e.ArrayReference.Type is not IArrayTypeSymbol at) throw Fail(e, "multi-dimensional array");
        int a = Address(e.ArrayReference);
        // the local may be `this` or another that the index changes: keep our own
        int keep = f.Local(V.I32), addr = f.Local(V.I32);
        f.Get(a); f.Set(keep);
        int i = Index(e, e.Indices[0], keep);
        f.Get(i); f.I32(c.Types.Size(at.ElementType)); f.Op(0x6C); f.Get(keep); f.Op(0x6A); f.Set(addr);
        return new MemPlace(this, at.ElementType, addr, 8);
    }

    // The index, checked against the length of the array or string at `of`.
    int Index(IOperation at, IOperation index, int of)
    {
        int i = f.Local(V.I32);
        Expr(index);
        if (c.Types.Of(index.Type)[0].T == V.I64) // long and ulong, as uint arithmetic with an int gives
        {
            int wide = f.Local(V.I64);
            f.Tee(wide);
            f.Get(of); f.Load32(4); f.Op(0xAD); f.Op(0x5A);
            Open(0x04);
            Trap(at, "index out of range");
            End();
            f.Get(wide); f.Op(0xA7); f.Set(i);
        }
        else
        {
            f.Tee(i);
            f.Get(of); f.Load32(4); f.Op(0x4F);
            Open(0x04);
            Trap(at, "index out of range");
            End();
        }
        return i;
    }

    // The place an expression names, or null when it is only a value.
    Place TryPlace(IOperation op)
    {
        switch (op)
        {
            case IParenthesizedOperation p: return TryPlace(p.Operand);
            case ILocalReferenceOperation l: return new LocalPlace(this, l.Type, vars[l.Local]);
            case IParameterReferenceOperation p: return new LocalPlace(this, p.Type, vars[p.Parameter]);
            case IInstanceReferenceOperation when structThis: return new LocalPlace(this, op.Type, self);
            case IArrayElementReferenceOperation e: return Element(e);
            case IFieldReferenceOperation r:
                {
                    var field = r.Field;
                    if (r.Instance != null && Types.IsStruct(field.ContainingType))
                    {
                        var p = TryPlace(r.Instance);
                        return p == null ? null : Sub(p, field);
                    }
                    if (r.Instance != null && c.IsScript(field.ContainingType))
                    {
                        int a = Address(r.Instance);
                        int keep = f.Local(V.I32);
                        f.Get(a); f.Set(keep);
                        var place = new MemPlace(this, field.Type, keep, c.FieldOffset(field));
                        if (r.Instance is IInstanceReferenceOperation || Compiler.Callback(field) is not { } name) return place;
                        return new CallbackPlace(this, place, Accessor(Compiler.CallbackProperty(field, name), get: false));
                    }
                    if (r.Instance == null && field.IsStatic && !field.IsConst && c.LayerOf(field) == Layer.Script)
                        return new MemPlace(this, field.Type, Statics(), c.FieldOffset(field));
                    return null;
                }
            case IPropertyReferenceOperation p when c.IsCompiled(Accessor(p.Property, get: false)):
                {
                    var receiver = Array.Empty<int>();
                    if (p.Instance != null)
                    {
                        int a = Address(p.Instance);
                        int keep = f.Local(V.I32);
                        f.Get(a); f.Set(keep);
                        receiver = new[] { keep };
                    }
                    return new PropertyPlace(this, p, receiver);
                }
            default: return null;
        }
    }

    Place PlaceOf(IOperation op) => TryPlace(op) ?? throw Fail(op, "assignment to " + op.Kind);

    void FieldLoad(IFieldReferenceOperation r)
    {
        var p = TryPlace(r);
        if (p != null) { p.Load(); return; }
        if (r.Instance == null)
        {
            if (r.Field.ContainingType.SpecialType == SpecialType.System_String && r.Field.Name == "Empty") { f.I32(c.Memory.String("")); return; }
            throw Fail(r, "static field");
        }
        // A field of a struct that is only a value.
        Expr(r.Instance);
        var all = new LocalPlace(this, r.Instance.Type, Stash(r.Instance.Type));
        Sub(all, r.Field).Load();
    }

    void Assign(ISimpleAssignmentOperation a, bool used)
    {
        if (a.IsRef) throw Fail(a, "ref local");
        var p = PlaceOf(a.Target);
        p.BeginStore();
        Expr(a.Value);
        int[] keep = null;
        if (used) { keep = Stash(a.Type); Gets(keep); }
        p.EndStore();
        if (used) Gets(keep);
    }

    void Compound(ICompoundAssignmentOperation a, bool used)
    {
        if (a.IsLifted) throw Fail(a, "nullable");
        var p = PlaceOf(a.Target);
        p.BeginStore();
        p.Load();
        var t = a.Target.Type;
        var st = Types.Under(t).SpecialType;
        if (a.OperatorMethod != null) { Expr(a.Value); CallStatic(a, a.OperatorMethod); }
        else if (st == SpecialType.System_String) { Text(a.Value); f.Call(c.Runtime("Strings", "Concat")); }
        else
        {
            Expr(a.Value);
            Arithmetic(a, a.OperatorKind, t, a.Value);
            Narrow(st);
        }
        int[] keep = null;
        if (used) { keep = Stash(t); Gets(keep); }
        p.EndStore();
        if (used) Gets(keep);
    }

    void Increment(IIncrementOrDecrementOperation a, bool used)
    {
        if (a.OperatorMethod != null || a.IsLifted) throw Fail(a, "++ or -- of this type");
        var p = PlaceOf(a.Target);
        var leaf = c.Types.Of(a.Target.Type)[0];
        var st = Types.Under(a.Target.Type).SpecialType;
        bool inc = a.Kind == OperationKind.Increment;
        int keep = used ? f.Local(leaf.T) : 0;
        p.BeginStore();
        p.Load();
        if (used && a.IsPostfix) f.Tee(keep);
        if (leaf.T == V.I32) { f.I32(1); f.Op((byte)(inc ? 0x6A : 0x6B)); Narrow(st); }
        else if (leaf.T == V.I64) { f.I64(1); f.Op((byte)(inc ? 0x7C : 0x7D)); }
        else if (leaf.T == V.F32) { f.F32(1); f.Op((byte)(inc ? 0x92 : 0x93)); }
        else { f.F64(1); f.Op((byte)(inc ? 0xA0 : 0xA1)); }
        if (used && !a.IsPostfix) f.Tee(keep);
        p.EndStore();
        if (used) f.Get(keep);
    }

    // Pushes the address of a new array of zeros.
    void NewArray(IArrayTypeSymbol t, Action length)
    {
        f.I32(c.ArrayType(t));
        f.I32(c.Types.Size(t.ElementType));
        length();
        f.Call(c.Runtime("Heap", "Array"));
    }

    void ArrayNew(IArrayCreationOperation a)
    {
        if (a.DimensionSizes.Length != 1 || a.Type is not IArrayTypeSymbol at) throw Fail(a, "multi-dimensional array");
        // A new array of scripts that is at once one of engine objects (Check lets it through without elements) is made as
        // that: it gets handles, which the collector would follow as addresses in an array of scripts.
        if (a.Parent is IConversionOperation { Type: IArrayTypeSymbol to } && c.IsScript(at.ElementType) && !c.IsScript(to.ElementType)) at = to;
        int size = c.Types.Size(at.ElementType);
        int p = f.Local(V.I32);
        NewArray(at, () =>
        {
            var length = a.DimensionSizes[0];
            Expr(length);
            if (c.Types.Of(length.Type)[0].T != V.I64) return;
            // what does not fit an int is too large: -1 is that too
            int wide = f.Local(V.I64);
            f.Set(wide);
            f.Get(wide); f.Op(0xA7); f.I32(-1);
            f.Get(wide); f.I64(int.MaxValue); f.Op(0x58);
            f.Op(0x1B);
        });
        f.Set(p);
        if (a.Initializer != null)
            for (int i = 0; i < a.Initializer.ElementValues.Length; i++)
            {
                var place = new MemPlace(this, at.ElementType, p, 8 + i * size);
                place.BeginStore();
                Expr(a.Initializer.ElementValues[i]);
                place.EndStore();
            }
        f.Get(p);
    }
}
