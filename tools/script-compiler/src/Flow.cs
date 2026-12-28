// foreach over arrays and strings, switch, and the patterns of switch and is.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed partial class Body
{
    // Over the array or string that was there at the start, by index.
    void ForEach(IForEachLoopOperation l)
    {
        var over = Bare(l.Collection);
        var variable = ((IVariableDeclaratorOperation)l.LoopControlVariable).Symbol;
        var element = (over.Type as IArrayTypeSymbol)?.ElementType;
        int a = Address(over), keep = f.Local(V.I32), i = f.Local(V.I32);
        f.Get(a); f.Set(keep);
        f.I32(0); f.Set(i);
        var here = vars[variable] = Temps(c.Types.Vals(variable.Type));
        labels[l.ExitLabel] = Open(0x02);
        var top = Open(0x03);
        f.Get(i); f.Get(keep); f.Load32(4); f.Op(0x4F); BrIf(labels[l.ExitLabel]);
        labels[l.ContinueLabel] = Open(0x02);
        f.Get(i); f.I32(element == null ? 2 : c.Types.Size(element)); f.Op(0x6C); f.Get(keep); f.Op(0x6A);
        if (element == null) f.Load(0x2F, 8);
        else
        {
            int at = f.Local(V.I32);
            f.Set(at);
            new MemPlace(this, element, at, 8).Load();
        }
        Converted(l, element ?? c.Special(SpecialType.System_Char), variable.Type);
        Sets(here);
        Stmt(l.Body);
        End();
        f.Get(i); f.I32(1); f.Op(0x6A); f.Set(i);
        Br(top);
        End();
        End();
    }

    // A block per section, the dispatch in the innermost: the clauses in their order, `default` last.
    void Switch(ISwitchOperation s)
    {
        Expr(s.Value);
        var value = Stash(s.Value.Type);
        var exit = labels[s.ExitLabel] = Open(0x02);
        var sections = new Label[s.Cases.Length];
        for (int k = sections.Length - 1; k >= 0; k--) sections[k] = Open(0x02);
        var rest = exit;
        for (int k = 0; k < sections.Length; k++)
            foreach (var clause in s.Cases[k].Clauses)
                switch (clause)
                {
                    case IDefaultCaseClauseOperation: rest = sections[k]; break;
                    case ISingleValueCaseClauseOperation v: Is(v, s.Value.Type, value, v.Value); BrIf(sections[k]); break;
                    case IPatternCaseClauseOperation { Guard: null } q: Match(q.Pattern, value); BrIf(sections[k]); break;
                    case IPatternCaseClauseOperation q:
                        var next = Open(0x02);
                        Match(q.Pattern, value); f.Op(0x45); BrIf(next);
                        Expr(q.Guard); BrIf(sections[k]);
                        End();
                        break;
                    default: throw Fail(clause, "case");
                }
        Br(rest);
        foreach (var section in s.Cases)
        {
            End();
            foreach (var x in section.Body) Stmt(x); // C# lets none of them go on into the next
        }
        End();
    }

    void SwitchValue(ISwitchExpressionOperation s)
    {
        Expr(s.Value);
        var value = Stash(s.Value.Type);
        var done = Open(0x02, c.Types.Vals(s.Type));
        foreach (var arm in s.Arms)
        {
            var next = Open(0x02);
            Match(arm.Pattern, value); f.Op(0x45); BrIf(next);
            if (arm.Guard != null) { Expr(arm.Guard); f.Op(0x45); BrIf(next); }
            Expr(arm.Value);
            Br(done);
            End();
        }
        Trap(s, "no arm matches");
        f.Op(0x00);
        End();
    }

    // Pushes whether the value of type t in the locals is the constant.
    void Is(IOperation at, ITypeSymbol t, int[] value, IOperation constant)
    {
        Gets(value);
        if (t.SpecialType == SpecialType.System_String) { Expr(constant); f.Call(c.Runtime("Strings", "Equal")); }
        else if (constant.ConstantValue is { HasValue: true, Value: float x } && float.IsNaN(x)) { Gets(value); f.Op(0x5C); } // only NaN differs from itself
        else { Expr(constant); Arithmetic(at, BinaryOperatorKind.Equals, t, constant); }
    }

    // Pushes whether the value in the locals matches p; a name that p declares gets it.
    void Match(IPatternOperation p, int[] value)
    {
        switch (p)
        {
            case IConstantPatternOperation k: Is(p, p.InputType, value, k.Value); break;
            case IDiscardPatternOperation: f.I32(1); break;
            case IRelationalPatternOperation r:
                Gets(value); Expr(r.Value);
                Arithmetic(r, r.OperatorKind, p.InputType, r.Value);
                break;
            case INegatedPatternOperation n: Match(n.Pattern, value); f.Op(0x45); break;
            case IBinaryPatternOperation b: // neither side does anything but look
                Match(b.LeftPattern, value);
                Match(b.RightPattern, value);
                f.Op((byte)(b.OperatorKind == BinaryOperatorKind.And ? 0x71 : 0x72));
                break;
            case ITypePatternOperation t: Gets(value); IsType(p.InputType, t.MatchedType); break;
            case IDeclarationPatternOperation d:
                var name = d.DeclaredSymbol as ILocalSymbol;
                var into = name == null ? null : vars[name] = Temps(c.Types.Vals(name.Type));
                // out of a box only when it is the right one: another may be shorter
                bool unbox = !d.MatchesNull && d.InputType.SpecialType == SpecialType.System_Object && d.MatchedType.IsValueType;
                if (into != null && !unbox) { Gets(value); Sets(into); }
                if (d.MatchesNull) { f.I32(1); break; } // `var x`
                Gets(value); IsType(d.InputType, d.MatchedType);
                if (into == null || !unbox) break;
                int fits = f.Local(V.I32);
                f.Tee(fits);
                Open(0x04);
                new MemPlace(this, name.Type, value[0], 4).Load();
                Sets(into);
                End();
                f.Get(fits);
                break;
            default: throw Fail(p, "pattern");
        }
    }
}
