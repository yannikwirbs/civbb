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
            case IFieldReferenceOperation r: FieldLoad(r); break;
            case IArrayElementReferenceOperation e: Element(e).Load(); break;
            case IPropertyReferenceOperation p: PropertyLoad(p); break;
            case IInvocationOperation i: Invoke(i); break;
            case IConversionOperation v: Conversion(v); break;
            case IIsTypeOperation t: Expr(t.ValueOperand); ClassIs(t.TypeOperand); break;
            case IIsPatternOperation p: IsDeclaration(p); break;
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

    // The reference under the implicit conversions to a base class.
    public static IOperation Bare(IOperation op)
    {
        while (op is IConversionOperation { Type.IsReferenceType: true, Operand.Type.IsReferenceType: true } v
            && (v.OperatorMethod == null) && v.Conversion.IsImplicit) op = v.Operand;
        return op;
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
        if (from == null) { if (v.Operand is IDefaultValueOperation || v.Operand.ConstantValue.HasValue) { Zeros(to); return; } throw Fail(v, "untyped operand"); }
        if (v.IsTryCast) { TryCast(v); return; }
        var conv = v.GetConversion();
        if (conv.IsNullable) throw Fail(v, "nullable");
        if (conv.IsBoxing) throw Fail(v, "boxing");
        if (conv.IsUnboxing) throw Fail(v, "unboxing");
        Expr(v.Operand);
        if (from.IsValueType && to.IsValueType)
        {
            if (!Types.IsStruct(to) && !Types.IsStruct(from)) Numeric(from, to);
            else if (!SymbolEqualityComparer.Default.Equals(from, to)) throw Fail(v, "struct conversion");
        }
        // down the hierarchy of scripts: null, or of the class
        else if (c.IsScript(from) && c.IsScript(to) && !Compiler.IsA(from, to))
        {
            int t = f.Local(V.I32);
            f.Tee(t); ClassIs(to); f.Op(0x45);
            f.Get(t); f.I32(0); f.Op(0x47); f.Op(0x71);
            Open(0x04);
            Trap(v, "invalid cast");
            End();
            f.Get(t);
        }
    }

    // The address on the stack becomes whether it is a script of class t; null is none.
    void ClassIs(ITypeSymbol t)
    {
        var (first, last) = c.Numbers(t);
        f.I32(first); f.I32(last - first);
        f.Call(c.Runtime("Classes", "Is"));
    }

    void TryCast(IConversionOperation v)
    {
        Expr(v.Operand);
        if (Compiler.IsA(v.Operand.Type, v.Type)) return;
        int t = f.Local(V.I32);
        f.Tee(t); f.I32(0);
        f.Get(t); ClassIs(v.Type);
        f.Op(0x1B);
    }

    // `x is T name`
    void IsDeclaration(IIsPatternOperation p)
    {
        var declared = (IDeclarationPatternOperation)p.Pattern;
        Expr(p.Value);
        int t = f.Local(V.I32);
        f.Tee(t);
        if (declared.DeclaredSymbol is ILocalSymbol l) { f.Get(t); f.Set((vars[l] = new[] { f.Local(V.I32) })[0]); }
        ClassIs(declared.MatchedType);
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
            Reference(l); Reference(r);
            f.Op((byte)(not ? 0x47 : 0x46));
            return;
        }
        if (Types.IsStruct(t)) throw Fail(b, "operator on a struct");
        Expr(l); Expr(r);
        Arithmetic(b, b.OperatorKind, t, r);
        if (b.OperatorKind is >= BinaryOperatorKind.Add and <= BinaryOperatorKind.RightShift) Narrow(Types.Under(b.Type).SpecialType);
    }

    // Pushes op as a string: itself, or what C#'s concatenation makes of it.
    void Text(IOperation op)
    {
        while (op is IConversionOperation v && v.OperatorMethod == null && v.Type.SpecialType == SpecialType.System_Object) op = v.Operand;
        Expr(op);
        if (op.Type != null) ToText(op, op.Type);
    }

    // The value of type t on the stack becomes a string. What has a text, and in which format, Check.Textual says.
    void ToText(IOperation at, ITypeSymbol t, string format = null)
    {
        if (t.TypeKind == TypeKind.Enum) throw Fail(at, "enum to text");
        var st = t.SpecialType;
        if (Formats.Number(st))
        {
            NumberText(t, Formats.Parse(format, st) ?? throw Fail(at, "format"));
            return;
        }
        switch (st)
        {
            case SpecialType.System_String: break;
            case SpecialType.System_Char: f.Call(c.Runtime("Strings", "FromChar")); break;
            case SpecialType.System_Boolean: f.Call(c.Runtime("Strings", "FromBool")); break;
            default: throw Fail(at, "boxing");
        }
    }

    void NumberText(ITypeSymbol t, NumberFormat n)
    {
        var st = t.SpecialType;
        if (st == SpecialType.System_Single)
        {
            if (n.Kind == 'G') { f.Call(c.Runtime("Numbers", "General")); return; }
            Layout(n);
            f.Call(c.Runtime("Numbers", "Fixed"));
            return;
        }
        var leaf = c.Types.Of(t)[0];
        if (n.Kind is 'X' or 'x')
        {
            // two's complement at the type's own width
            if (leaf.T == V.I32) f.Op(0xAD);
            if (leaf.Size < 4) { f.I64((1L << (8 * leaf.Size)) - 1); f.Op(0x83); }
            f.I32(n.Min); f.I32(n.Kind == 'x' ? 1 : 0);
            f.Call(c.Runtime("Numbers", "Hex"));
            return;
        }
        if (leaf.T == V.I32) f.Op((byte)(Unsigned(st) ? 0xAD : 0xAC));
        if (n.Kind == 'G') { f.Call(c.Runtime("Strings", st == SpecialType.System_UInt64 ? "FromULong" : "FromLong")); return; }
        Layout(n);
        f.Call(c.Runtime("Numbers", st == SpecialType.System_UInt64 ? "Unsigned" : "Integer"));
    }

    void Layout(NumberFormat n)
    {
        f.I32(n.Min); f.I32(n.Places); f.I32(n.Optional); f.I32(n.Commas ? 1 : 0);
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
