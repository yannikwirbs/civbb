// What a null reference decides: ?., ?? and ??=.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    // The receivers of the ?. that enclose what is being emitted, the innermost on top.
    readonly Stack<int> receivers = new();

    // `a?.b`: a reference, or, with `used` false, only what b does.
    void Conditional(IConditionalAccessOperation q, bool used)
    {
        Expr(q.Operation);
        int r = f.Local(V.I32);
        f.Tee(r);
        Open(0x04, used ? new[] { V.I32 } : Array.Empty<byte>());
        receivers.Push(r);
        if (used) { Expr(q.WhenNotNull); Else(); f.I32(0); }
        else Discard(q.WhenNotNull);
        receivers.Pop();
        End();
    }

    void Coalesce(ICoalesceOperation o)
    {
        Expr(o.Value); // of a reference, the conversion to the result changes nothing but to box an engine object
        int t = f.Local(V.I32);
        f.Tee(t);
        Open(0x04, V.I32);
        f.Get(t);
        if (o.Type.SpecialType == SpecialType.System_Object && Types.IsHandle(o.Value.Type)) Box(o.Value.Type);
        Else();
        Expr(o.WhenNull);
        End();
    }

    void CoalesceAssign(ICoalesceAssignmentOperation a, bool used)
    {
        var p = PlaceOf(a.Target);
        int t = f.Local(V.I32);
        p.Load();
        f.Tee(t); f.Op(0x45);
        Open(0x04);
        p.BeginStore();
        Expr(a.Value);
        f.Tee(t);
        p.EndStore();
        End();
        if (used) f.Get(t);
    }
}
