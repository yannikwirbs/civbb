// foreach over arrays and strings.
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
}
