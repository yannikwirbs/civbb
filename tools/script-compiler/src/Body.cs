// One function body: locals, statements and control flow, and the checks that end an actor.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    readonly Compiler c;
    readonly Method m;
    readonly Func f;
    readonly Dictionary<ISymbol, int[]> vars = new(SymbolEqualityComparer.Default); // locals and parameters
    int[] self; // script: the address; engine class: the number; struct: the fields
    bool structThis;
    readonly Dictionary<ILabelSymbol, Label> labels = new(SymbolEqualityComparer.Default);

    public Body(Compiler compiler, Method method) { c = compiler; m = method; f = m.Func; }

    List<Instance> world => c.World;
    string worldPath => c.WorldPath;

    static CompileError Fail(IOperation op, string what) =>
        CompileError.At(op.Syntax.GetLocation(), $"not supported: {what} `{op.Syntax.ToString().Split('\n')[0].Trim()}`");

    int[] Temps(IEnumerable<byte> types) => types.Select(t => f.Local(t)).ToArray();
    void Gets(int[] l) { foreach (var i in l) f.Get(i); }
    void Sets(int[] l) { for (int i = l.Length - 1; i >= 0; i--) f.Set(l[i]); }
    int[] Stash(ITypeSymbol t) { var l = Temps(c.Types.Vals(t)); Sets(l); return l; }
    void Zeros(ITypeSymbol t) { foreach (var l in c.Types.Of(t)) f.Zero(l.T); }
    void Drop(int n) { for (int i = 0; i < n; i++) f.Op(0x1A); }

    Label Open(byte op, params byte[] results)
    {
        var label = new Label();
        var i = f.Op(op);
        i.Label = label;
        i.Results = results;
        return label;
    }
    void Else() => f.Op(0x05);
    void End() => f.Op(0x0B);
    void Br(Label to) => f.Op(0x0C).Label = to;
    void BrIf(Label to) => f.Op(0x0D).Label = to;

    // Says where and ends the actor.
    void Trap(IOperation at, string what)
    {
        var s = at.Syntax.GetLocation().GetLineSpan();
        f.I32(c.Memory.String($"{Path.GetFileName(s.Path)}:{s.StartLinePosition.Line + 1}: {what}"));
        f.Call(c.Runtime("Trapper", "At"));
    }

    public static bool WritesThis(Compiler c, IMethodSymbol m) => WritesThis(c, m, new(SymbolEqualityComparer.Default));

    static bool WritesThis(Compiler c, IMethodSymbol m, HashSet<ISymbol> seen)
    {
        if (!seen.Add(m)) return false; // looked at further up
        var n = m.DeclaringSyntaxReferences[0].GetSyntax();
        var op = c.Model(n).GetOperation(n);
        static bool Rooted(IOperation o) => o is IInstanceReferenceOperation || o is IFieldReferenceOperation { Instance: { } i } && Rooted(i);
        return op != null && op.DescendantsAndSelf().Any(o =>
            o is IAssignmentOperation a && Rooted(a.Target)
            || o is IIncrementOrDecrementOperation d && Rooted(d.Target)
            || o is IArgumentOperation { Parameter.RefKind: RefKind.Ref or RefKind.Out } r && Rooted(r.Value)
            // a call of another method of the struct may write too
            || o is IInvocationOperation { Instance: { } i } call && Types.IsStruct(call.TargetMethod.ContainingType) && Rooted(i)
                && c.IsCompiled(call.TargetMethod) && WritesThis(c, call.TargetMethod, seen));
    }

    public void Emit()
    {
        var s = m.Symbol;
        int n = 0;
        bool ctor = s.MethodKind == MethodKind.Constructor;
        int[] Take(ITypeSymbol t) { var k = c.Types.Vals(t).Length; var r = Enumerable.Range(n, k).ToArray(); n += k; return r; }
        structThis = Types.IsStruct(s.ContainingType);
        if (!s.IsStatic && !ctor) self = Take(s.ContainingType);
        foreach (var p in s.Parameters) vars[p] = Take(p.Type);
        if (ctor) self = Temps(c.Types.Vals(s.ContainingType));
        var syntax = s.DeclaringSyntaxReferences[0].GetSyntax();
        if (syntax is AccessorDeclarationSyntax { Body: null, ExpressionBody: null }) { AutoAccessor(s); return; }
        var op = c.Model(syntax).GetOperation(syntax);
        switch (op)
        {
            case IMethodBodyOperation b: Stmt(b.BlockBody ?? b.ExpressionBody); break;
            case IConstructorBodyOperation k:
                if (k.Initializer != null) throw Fail(k.Initializer, "constructor chaining");
                Stmt(k.BlockBody ?? k.ExpressionBody); break;
            case IBlockOperation b: Stmt(b); break;
            default: throw CompileError.At(syntax.GetLocation(), "not supported: a method body of this form");
        }
        if (ctor) Gets(self);
        else if (s.ReturnsVoid) CopyOuts();
        else f.Op(0x00); // every path returns
    }

    // `get;` and `set;`: the field the property is backed by.
    void AutoAccessor(IMethodSymbol s)
    {
        var field = s.ContainingType.GetMembers().OfType<IFieldSymbol>()
            .Single(x => SymbolEqualityComparer.Default.Equals(x.AssociatedSymbol, s.AssociatedSymbol));
        if (field.IsStatic) self = new[] { Statics() };
        if (structThis && !field.IsStatic) // only a getter: a struct's setters are refused
        {
            var leaf = c.Types.Within(s.ContainingType, field).leaf;
            Gets(self[leaf..(leaf + c.Types.Of(field.Type).Length)]);
            return;
        }
        var place = new MemPlace(this, field.Type, self[0], c.FieldOffset(field));
        if (s.MethodKind == MethodKind.PropertyGet) { place.Load(); return; }
        place.BeginStore();
        Gets(vars[s.Parameters[0]]);
        place.EndStore();
    }

    void CopyOuts()
    {
        if (m.ThisByRef) Gets(self);
        foreach (var p in m.CopyOut) Gets(vars[p]);
    }

    void Stmt(IOperation op)
    {
        switch (op)
        {
            case null: break;
            case IBlockOperation b: foreach (var x in b.Operations) Stmt(x); break;
            case IEmptyOperation: break;
            case IExpressionStatementOperation e: Discard(e.Operation); break;
            case IVariableDeclarationGroupOperation g:
                foreach (var d in g.Declarations)
                    foreach (var v in d.Declarators)
                    {
                        if (v.Symbol.IsRef) throw Fail(v, "ref local");
                        var l = vars[v.Symbol] = Temps(c.Types.Vals(v.Symbol.Type));
                        var init = v.Initializer ?? d.Initializer;
                        if (init != null) Expr(init.Value);
                        else Zeros(v.Symbol.Type);
                        Sets(l);
                    }
                break;
            case IConditionalOperation i:
                Expr(i.Condition);
                Open(0x04);
                Stmt(i.WhenTrue);
                if (i.WhenFalse != null) { Else(); Stmt(i.WhenFalse); }
                End();
                break;
            case IForLoopOperation l:
                foreach (var x in l.Before) Stmt(x);
                Loop(l, l.Condition, () => Stmt(l.Body), () => { foreach (var x in l.AtLoopBottom) Stmt(x); }, false);
                break;
            case IForEachLoopOperation l: ForEach(l); break;
            case ISwitchOperation s: Switch(s); break;
            case IWhileLoopOperation w:
                if (w.ConditionIsUntil || w.IgnoredCondition != null) throw Fail(w, "until loop");
                Loop(w, w.Condition, () => Stmt(w.Body), null, !w.ConditionIsTop);
                break;
            case IBranchOperation br:
                if (br.BranchKind == BranchKind.GoTo || !labels.TryGetValue(br.Target, out var target)) throw Fail(br, "goto");
                Br(target);
                break;
            case IReturnOperation r:
                if (r.Kind != OperationKind.Return) throw Fail(r, "yield");
                if (r.ReturnedValue != null) Expr(r.ReturnedValue);
                if (m.Symbol.MethodKind == MethodKind.Constructor) Gets(self); else CopyOuts();
                f.Op(0x0F);
                break;
            default: throw Fail(op, "statement " + op.Kind);
        }
    }

    // `bottom` is what `continue` still does before the next turn, or null.
    void Loop(ILoopOperation l, IOperation condition, Action body, Action bottom, bool atBottom)
    {
        labels[l.ExitLabel] = Open(0x02);
        var top = Open(0x03);
        if (condition != null && !atBottom) { Expr(condition); f.Op(0x45); BrIf(labels[l.ExitLabel]); }
        labels[l.ContinueLabel] = Open(0x02);
        body();
        End();
        bottom?.Invoke();
        if (atBottom) { Expr(condition); BrIf(top); } else Br(top);
        End();
        End();
    }

    // An expression whose value is not used.
    void Discard(IOperation op)
    {
        switch (op)
        {
            case ISimpleAssignmentOperation a: Assign(a, false); break;
            case ICompoundAssignmentOperation a: Compound(a, false); break;
            case IIncrementOrDecrementOperation a: Increment(a, false); break;
            case IConditionalAccessOperation q: Conditional(q, false); break;
            case ICoalesceAssignmentOperation a: CoalesceAssign(a, false); break;
            default:
                Expr(op);
                if (op.Type != null) Drop(c.Types.Of(op.Type).Length);
                break;
        }
    }
}
