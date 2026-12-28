// Values as text: concatenation, ToString, interpolation, string.Format and the names of enums (ADR 0282).
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    // Pushes op as a string: itself, or what C#'s concatenation makes of it.
    void Text(IOperation op)
    {
        op = Formats.Unboxed(op);
        Expr(op);
        if (op.Type != null) ToText(op, op.Type);
    }

    // The value of type t on the stack becomes a string. What has a text, and in which format, Check.Textual says.
    void ToText(IOperation at, ITypeSymbol t, string format = null)
    {
        if (t.TypeKind == TypeKind.Enum) { f.Call(c.EnumText((INamedTypeSymbol)t)); return; }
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
            default:
                var own = c.TextMethod(t) ?? throw Fail(at, "boxing");
                var x = c.Use(own);
                f.Call(x.Func);
                if (x.ThisByRef) Drop(c.Types.Vals(t).Length); // of a copy
                break;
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

    void Interpolated(IInterpolatedStringOperation s)
    {
        var values = new List<IOperation>();
        var pieces = new List<Piece>();
        foreach (var part in s.Parts)
            if (part is IInterpolationOperation hole)
            {
                pieces.Add(new(null, values.Count, (string)hole.FormatString?.ConstantValue.Value));
                values.Add(hole.Expression);
            }
            else
            {
                var text = (string)((IInterpolatedStringTextOperation)part).Text.ConstantValue.Value;
                pieces.Add(new(text.Replace("{{", "{").Replace("}}", "}")));
            }
        Assemble(values, pieces);
    }

    void StringFormat(IInvocationOperation i) => Assemble(Formats.Arguments(i),
        Formats.Split((string)i.Arguments[0].Value.ConstantValue.Value) ?? throw Fail(i, "format"));

    // Every value once and in order, then the string out of the pieces.
    void Assemble(IReadOnlyList<IOperation> values, List<Piece> pieces)
    {
        var held = new List<(IOperation op, int[] locals)>();
        foreach (var v in values)
        {
            var op = Formats.Unboxed(v);
            Expr(op);
            var l = op.Type == null ? Temps(new[] { V.I32 }) : Temps(c.Types.Vals(op.Type));
            Sets(l);
            held.Add((op, l));
        }
        f.I32(c.Memory.String(""));
        foreach (var p in pieces)
        {
            if (p.Text != null) f.I32(c.Memory.String(p.Text));
            else
            {
                var (op, l) = held[p.Index];
                Gets(l);
                if (op.Type != null) ToText(op, op.Type, p.Format);
            }
            f.Call(c.Runtime("Strings", "Concat"));
        }
    }

    // A function of one parameter, the value: its name, else the number.
    public void EnumName(INamedTypeSymbol t)
    {
        var under = t.EnumUnderlyingType;
        bool wide = c.Types.Of(under)[0].T == V.I64, unsigned = Unsigned(under.SpecialType);
        foreach (var (value, name) in Formats.Names(t))
        {
            f.Get(0);
            if (wide) f.I64(unchecked((long)value)); else f.I32(unchecked((int)value));
            f.Op((byte)(wide ? 0x51 : 0x46));
            Open(0x04);
            f.I32(c.Memory.String(name));
            f.Op(0x0F);
            End();
        }
        f.Get(0);
        NumberText(under, new('G'));
    }
}
