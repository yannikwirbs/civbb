// Expressions: constants, operators and conversions.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    // Pushes the leaves of op's value.
    void Expr(IOperation op)
    {
        if (op.ConstantValue.HasValue) { Constant(op); return; }
        switch (op)
        {
            case IParenthesizedOperation p: Expr(p.Operand); break;
            case ILocalReferenceOperation l: Gets(vars[l.Local]); break;
            case IParameterReferenceOperation p: Gets(vars[p.Parameter]); break;
            case IInstanceReferenceOperation: Gets(self); break;
            case IConditionalAccessInstanceOperation: f.Get(receivers.Peek()); break;
            case IConditionalAccessOperation q: Conditional(q, true); break;
            case ICoalesceOperation o: Coalesce(o); break;
            case ICoalesceAssignmentOperation a: CoalesceAssign(a, true); break;
            case IFieldReferenceOperation r: FieldLoad(r); break;
            case IArrayElementReferenceOperation e: Element(e).Load(); break;
            case IPropertyReferenceOperation p: PropertyLoad(p); break;
            case IInvocationOperation i: Invoke(i); break;
            case IInterpolatedStringOperation s: Interpolated(s); break;
            case IConversionOperation v: Conversion(v); break;
            case IIsTypeOperation t: Expr(t.ValueOperand); IsType(t.ValueOperand.Type, t.TypeOperand); break;
            case IIsPatternOperation p: Expr(p.Value); Match(p.Pattern, Stash(p.Value.Type)); break;
            case ISwitchExpressionOperation s: SwitchValue(s); break;
            case IBinaryOperation b: Binary(b); break;
            case IUnaryOperation u: Unary(u); break;
            case ISimpleAssignmentOperation a: Assign(a, true); break;
            case ICompoundAssignmentOperation a: Compound(a, true); break;
            case IIncrementOrDecrementOperation a: Increment(a, true); break;
            case IConditionalOperation i:
                Expr(i.Condition);
                Open(0x04, c.Types.Vals(i.Type));
                Expr(i.WhenTrue); Else(); Expr(i.WhenFalse);
                End();
                break;
            case IArrayCreationOperation a: ArrayNew(a); break;
            case IObjectCreationOperation n: Create(n); break;
            case IDefaultValueOperation d: Zeros(d.Type); break;
            default: throw Fail(op, "expression " + op.Kind);
        }
    }

    void Constant(IOperation op)
    {
        var v = op.ConstantValue.Value;
        switch (v)
        {
            case null: if (op.Type == null) f.I32(0); else Zeros(op.Type); break;
            case string s: f.I32(c.Memory.String(s)); break;
            case bool b: f.I32(b ? 1 : 0); break;
            case float x: f.F32(x); break;
            case double x: f.F64(x); break;
            case long x: f.I64(x); break;
            case ulong x: f.I64(unchecked((long)x)); break;
            case uint x: f.I32(unchecked((int)x)); break;
            case char x: f.I32(x); break;
            case int or short or ushort or byte or sbyte: f.I32(Convert.ToInt32(v)); break;
            default: throw Fail(op, "constant " + v.GetType().Name);
        }
    }

    static bool Unsigned(SpecialType t) => t is SpecialType.System_Byte or SpecialType.System_UInt16 or SpecialType.System_UInt32
        or SpecialType.System_UInt64 or SpecialType.System_Char or SpecialType.System_Boolean;
    static bool Small(SpecialType t) => t is SpecialType.System_Byte or SpecialType.System_SByte or SpecialType.System_Int16
        or SpecialType.System_UInt16 or SpecialType.System_Char;

    // Converts the primitive on the stack.
    void Numeric(ITypeSymbol from, ITypeSymbol to)
    {
        var a = Types.Under(from).SpecialType;
        var b = Types.Under(to).SpecialType;
        if (a == b) return;
        byte x = c.Types.Of(from)[0].T, y = c.Types.Of(to)[0].T;
        bool au = Unsigned(a), bu = Unsigned(b);
        if (x == V.I32 && y == V.I64) f.Op((byte)(au ? 0xAD : 0xAC));
        else if (x == V.I64 && y == V.I32) f.Op(0xA7);
        else if (x == V.I32 && y == V.F32) f.Op((byte)(au ? 0xB3 : 0xB2));
        else if (x == V.I32 && y == V.F64) f.Op((byte)(au ? 0xB8 : 0xB7));
        else if (x == V.I64 && y == V.F32) f.Op((byte)(au ? 0xB5 : 0xB4));
        else if (x == V.I64 && y == V.F64) f.Op((byte)(au ? 0xBA : 0xB9));
        else if (x == V.F32 && y == V.F64) f.Op(0xBB);
        else if (x == V.F64 && y == V.F32) f.Op(0xB6);
        else if (x is V.F32 or V.F64 && y is V.I32 or V.I64) // saturating: NaN gives 0
            f.Op(0xFC, (y == V.I64 ? 4 : 0) + (x == V.F64 ? 2 : 0) + (bu && !Small(b) ? 1 : 0));
        if (y == V.I32) Narrow(b);
    }

    void Narrow(SpecialType t)
    {
        if (t == SpecialType.System_Byte) { f.I32(0xFF); f.Op(0x71); }
        else if (t == SpecialType.System_SByte) f.Op(0xC0);
        else if (t is SpecialType.System_UInt16 or SpecialType.System_Char) { f.I32(0xFFFF); f.Op(0x71); }
        else if (t == SpecialType.System_Int16) f.Op(0xC1);
    }

    static bool IsEngineObject(IMethodSymbol m) =>
        m?.ContainingType is { Name: "Object", ContainingNamespace.Name: "UnityEngine" };

    // The reference under the implicit conversions to a base class; not one that boxes a handle.
    public static IOperation Bare(IOperation op)
    {
        while (op is IConversionOperation { Type.IsReferenceType: true, Operand.Type.IsReferenceType: true } v
            && (v.OperatorMethod == null) && v.Conversion.IsImplicit
            && !(v.Type.SpecialType == SpecialType.System_Object && Types.IsHandle(v.Operand.Type))) op = v.Operand;
        return op;
    }

    // Whether both sides of `==` are players or null, which C# writes as a comparison of objects.
    public static bool Players(IBinaryOperation b)
    {
        static bool Null(IOperation o) => o.ConstantValue is { HasValue: true, Value: null };
        static bool Player(IOperation o) => Formats.Unboxed(o).Type is { } t && Types.IsPlayer(t);
        var (l, r) = (b.LeftOperand, b.RightOperand);
        return (Player(l) || Null(l)) && (Player(r) || Null(r)) && (Player(l) || Player(r));
    }

    // A reference as a number to compare: an object's own, or a script's address.
    void Reference(IOperation op) => Expr(Bare(op));

    void Conversion(IConversionOperation v)
    {
        var from = v.Operand.Type;
        var to = v.Type;
        if (v.OperatorMethod is { } op)
        {
            if (IsEngineObject(op) && to.SpecialType == SpecialType.System_Boolean)
            { Reference(v.Operand); f.I32(0); f.Op(0x47); return; }
            Expr(v.Operand);
            CallStatic(v, op);
            return;
        }
        if (c.FoundScript(v)) { Expr(v.Operand); return; }
        if (from == null) { if (v.Operand is IDefaultValueOperation || v.Operand.ConstantValue.HasValue) { Zeros(to); return; } throw Fail(v, "untyped operand"); }
        if (v.IsTryCast) { TryCast(v); return; }
        var conv = v.GetConversion();
        if (conv.IsNullable) throw Fail(v, "nullable");
        Expr(v.Operand);
        Converted(v, from, to);
    }

    // The value of type `from` on the stack becomes one of `to`: a number converted, a script or an engine object
    // checked on the way down, or a value boxed or taken out of its box.
    void Converted(IOperation at, ITypeSymbol from, ITypeSymbol to)
    {
        bool fromObject = from.SpecialType == SpecialType.System_Object;
        if (to.SpecialType == SpecialType.System_Object)
        {
            if (!fromObject && Boxed(from)) Box(from);
        }
        else if (fromObject) Cast(at, to);
        else if (from.IsValueType && to.IsValueType)
        {
            if (!Types.IsStruct(to) && !Types.IsStruct(from)) Numeric(from, to);
            else if (!SymbolEqualityComparer.Default.Equals(from, to)) throw Fail(at, "struct conversion");
        }
        // down the hierarchy of scripts or of engine types: null, or of the class
        else if ((c.IsScript(from) && c.IsScript(to) || Types.IsEngine(from) && Types.IsEngine(to)) && !Compiler.IsA(from, to))
        {
            int t = f.Local(V.I32);
            f.Tee(t); IsType(from, to); f.Op(0x45);
            f.Get(t); f.I32(0); f.Op(0x47); f.Op(0x71);
            Open(0x04);
            Trap(at, "invalid cast");
            End();
            f.Get(t);
        }
    }

    // Whether a value of type t is put in a box to be an object: what is not an address.
    static bool Boxed(ITypeSymbol t) => t.IsValueType || Types.IsHandle(t);

    // The value of type t on the stack becomes the address of its box; a handle's null stays 0.
    void Box(ITypeSymbol t)
    {
        var (type, size) = c.Box(t);
        var value = Stash(t);
        int box = f.Local(V.I32);
        void Fill()
        {
            f.I32(type); f.I32(size);
            f.Call(c.Runtime("Heap", "Object"));
            f.Set(box);
            var place = new MemPlace(this, t, box, 4);
            place.BeginStore();
            Gets(value);
            place.EndStore();
        }
        if (Types.IsHandle(t)) { Gets(value); Open(0x04); Fill(); End(); }
        else Fill();
        f.Get(box);
    }

    // The object on the stack becomes a t; what is not exactly that ends the actor, null too where t is a value.
    void Cast(IOperation at, ITypeSymbol t)
    {
        int o = f.Local(V.I32);
        f.Tee(o); ClassIs(t); f.Op(0x45);
        if (!t.IsValueType) { f.Get(o); f.I32(0); f.Op(0x47); f.Op(0x71); }
        Open(0x04);
        Trap(at, "invalid cast");
        End();
        if (t.IsValueType) new MemPlace(this, t, o, 4).Load();
        else
        {
            f.Get(o);
            if (Types.IsHandle(t)) f.Load32(4); // of null: memory is 0 there
        }
    }

    // The address on the stack becomes whether it is a t, a script of that class or a derived one; null is none.
    void ClassIs(ITypeSymbol t)
    {
        if (t.SpecialType == SpecialType.System_Object) { f.I32(0); f.Op(0x47); return; }
        var (first, last) = c.IsScript(t) ? c.Numbers(t) : (c.Kind(t), c.Kind(t));
        f.I32(first); f.I32(last - first);
        f.Call(c.Runtime("Classes", "Is"));
    }

    // The reference of type `from` on the stack becomes whether it is a `to`; null is none.
    void IsType(ITypeSymbol from, ITypeSymbol to)
    {
        if (Types.IsEngine(from)) EngineIs(from, to);
        else ClassIs(to);
    }

    // An engine object's handle says whether it is an asset's and of which kind, or which components its object has.
    // GameObject, Transform and Component share it, so of those only "an object of the scene" can be told.
    void EngineIs(ITypeSymbol from, ITypeSymbol to)
    {
        if (Compiler.IsA(from, to)) { f.I32(0); f.Op(0x47); return; }
        int h = f.Local(V.I32);
        f.Set(h);
        int mask = c.KindMask(to), kind = Compiler.AssetNumber(to);
        if (kind != 0)
        {
            f.Get(h); f.I32(Asset); f.Op(0x71);
            Open(0x04, V.I32);
            f.Get(h); f.Call(c.HostImport("AssetKind")); f.I32(kind); f.Op(0x46);
        }
        else
        {
            // neither null nor an asset: the host stops a module that asks for the components of either
            f.Get(h); f.I32(1); f.Op(0x6B); f.I32(Asset - 1); f.Op(0x49);
            if (mask == 0) return;
            Open(0x04, V.I32);
            f.Get(h); f.I32(mask); f.Call(c.HostImport("FindComponent")); f.I32(0); f.Op(0x47);
        }
        Else();
        f.I32(0);
        End();
    }

    void TryCast(IConversionOperation v)
    {
        Expr(v.Operand);
        if (v.Type.SpecialType == SpecialType.System_Object) { Converted(v, v.Operand.Type, v.Type); return; }
        if (Compiler.IsA(v.Operand.Type, v.Type)) return;
        int t = f.Local(V.I32);
        f.Tee(t); f.I32(0);
        f.Get(t); IsType(v.Operand.Type, v.Type);
        f.Op(0x1B);
    }

    void Unary(IUnaryOperation u)
    {
        if (u.OperatorMethod != null) { Expr(u.Operand); CallStatic(u, u.OperatorMethod); return; }
        var t = c.Types.Of(u.Type)[0].T;
        switch (u.OperatorKind)
        {
            case UnaryOperatorKind.Plus: Expr(u.Operand); break;
            case UnaryOperatorKind.Not: Expr(u.Operand); f.Op(0x45); break;
            case UnaryOperatorKind.Minus:
                if (t == V.F32) { Expr(u.Operand); f.Op(0x8C); }
                else if (t == V.F64) { Expr(u.Operand); f.Op(0x9A); }
                else { f.Zero(t); Expr(u.Operand); f.Op((byte)(t == V.I64 ? 0x7D : 0x6B)); }
                break;
            case UnaryOperatorKind.BitwiseNegation:
                Expr(u.Operand);
                if (t == V.I64) { f.I64(-1); f.Op(0x85); } else { f.I32(-1); f.Op(0x73); Narrow(Types.Under(u.Type).SpecialType); }
                break;
            default: throw Fail(u, "unary " + u.OperatorKind);
        }
    }

    void Binary(IBinaryOperation b)
    {
        if (b.IsLifted) throw Fail(b, "nullable");
        var l = b.LeftOperand;
        var r = b.RightOperand;
        bool not = b.OperatorKind == BinaryOperatorKind.NotEquals;
        if (IsEngineObject(b.OperatorMethod))
        {
            Reference(l); Reference(r);
            f.Op((byte)(not ? 0x47 : 0x46));
            return;
        }
        if (b.OperatorMethod != null) { Expr(l); Expr(r); CallStatic(b, b.OperatorMethod); return; }
        if (b.OperatorKind is BinaryOperatorKind.ConditionalAnd or BinaryOperatorKind.ConditionalOr)
        {
            bool and = b.OperatorKind == BinaryOperatorKind.ConditionalAnd;
            Expr(l);
            Open(0x04, V.I32);
            if (and) { Expr(r); Else(); f.I32(0); } else { f.I32(1); Else(); Expr(r); }
            End();
            return;
        }
        if (b.Type.SpecialType == SpecialType.System_String) { Text(l); Text(r); f.Call(c.Runtime("Strings", "Concat")); return; }
        var t = l.Type ?? r.Type ?? throw Fail(b, "untyped operands");
        bool equality = b.OperatorKind is BinaryOperatorKind.Equals || not;
        if (equality && (t.IsReferenceType || r.Type?.IsReferenceType == true))
        {
            if (l.Type?.SpecialType == SpecialType.System_String && r.Type?.SpecialType == SpecialType.System_String
                || t.SpecialType == SpecialType.System_String && r.ConstantValue.HasValue)
            {
                Expr(l); Expr(r);
                f.Call(c.Runtime("Strings", "Equal"));
                if (not) f.Op(0x45);
                return;
            }
            if (Players(b)) { l = Formats.Unboxed(l); r = Formats.Unboxed(r); }
            Reference(l); Reference(r);
            f.Op((byte)(not ? 0x47 : 0x46));
            return;
        }
        if (Types.IsStruct(t)) throw Fail(b, "operator on a struct");
        Expr(l); Expr(r);
        Arithmetic(b, b.OperatorKind, t, r);
        if (b.OperatorKind is >= BinaryOperatorKind.Add and <= BinaryOperatorKind.RightShift) Narrow(Types.Under(b.Type).SpecialType);
    }

    // The two operands are on the stack; t is the type they are computed in.
    void Arithmetic(IOperation at, BinaryOperatorKind kind, ITypeSymbol t, IOperation right)
    {
        var leaf = c.Types.Of(t)[0];
        var st = Types.Under(t).SpecialType;
        var u = Unsigned(st);
        int op;
        if (leaf.T is V.I32 or V.I64)
        {
            bool w = leaf.T == V.I64;
            if (w && kind is BinaryOperatorKind.LeftShift or BinaryOperatorKind.RightShift) f.Op(0xAD);
            int cmp = w ? 0x51 : 0x46, ar = w ? 0x7C : 0x6A;
            // Wasm itself traps on 0; this says where first
            if (kind is BinaryOperatorKind.Divide or BinaryOperatorKind.Remainder
                && !(right.ConstantValue.HasValue && Convert.ToDecimal(right.ConstantValue.Value) != 0))
            {
                int d = f.Local(leaf.T);
                f.Tee(d);
                f.Op((byte)(w ? 0x50 : 0x45));
                Open(0x04);
                Trap(at, "division by zero");
                End();
                f.Get(d);
            }
            op = kind switch
            {
                BinaryOperatorKind.Equals => cmp,
                BinaryOperatorKind.NotEquals => cmp + 1,
                BinaryOperatorKind.LessThan => cmp + (u ? 3 : 2),
                BinaryOperatorKind.GreaterThan => cmp + (u ? 5 : 4),
                BinaryOperatorKind.LessThanOrEqual => cmp + (u ? 7 : 6),
                BinaryOperatorKind.GreaterThanOrEqual => cmp + (u ? 9 : 8),
                BinaryOperatorKind.Add => ar,
                BinaryOperatorKind.Subtract => ar + 1,
                BinaryOperatorKind.Multiply => ar + 2,
                BinaryOperatorKind.Divide => ar + (u ? 4 : 3),
                BinaryOperatorKind.Remainder => ar + (u ? 6 : 5),
                BinaryOperatorKind.And => ar + 7,
                BinaryOperatorKind.Or => ar + 8,
                BinaryOperatorKind.ExclusiveOr => ar + 9,
                BinaryOperatorKind.LeftShift => ar + 10,
                BinaryOperatorKind.RightShift => ar + (u ? 12 : 11),
                _ => 0
            };
        }
        else
        {
            bool w = leaf.T == V.F64;
            if (kind == BinaryOperatorKind.Remainder)
            {
                if (w) throw Fail(at, "double remainder");
                f.Call(c.Runtime("Floats", "Rem"));
                return;
            }
            int cmp = w ? 0x61 : 0x5B, ar = w ? 0xA0 : 0x92;
            op = kind switch
            {
                BinaryOperatorKind.Equals => cmp,
                BinaryOperatorKind.NotEquals => cmp + 1,
                BinaryOperatorKind.LessThan => cmp + 2,
                BinaryOperatorKind.GreaterThan => cmp + 3,
                BinaryOperatorKind.LessThanOrEqual => cmp + 4,
                BinaryOperatorKind.GreaterThanOrEqual => cmp + 5,
                BinaryOperatorKind.Add => ar,
                BinaryOperatorKind.Subtract => ar + 1,
                BinaryOperatorKind.Multiply => ar + 2,
                BinaryOperatorKind.Divide => ar + 3,
                _ => 0
            };
        }
        if (op == 0) throw Fail(at, "operator " + kind);
        f.Op((byte)op);
    }
}
