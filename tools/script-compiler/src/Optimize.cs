// The one pass over the intermediate form: struct copies and unused locals go away.
namespace Civbb.ScriptCompiler;

static class Optimize
{
    const byte Get = 0x20, Set = 0x21, Tee = 0x22, Drop = 0x1A;

    public static void Run(Func f)
    {
        int n = f.Params.Length + f.Locals.Count;
        var gets = new int[n];
        var sets = new int[n];
        foreach (var i in f.Code)
            if (i.Op == Get) gets[i.A]++;
            else if (i.Op is Set or Tee) sets[i.A]++;

        var code = new List<Insn>(f.Code.Count);
        foreach (var i in f.Code)
        {
            var x = i;
            // a local nobody reads is not written
            if (x.Op is Set or Tee && gets[x.A] == 0)
            {
                if (x.Op == Tee) continue;
                x = new Insn { Op = Drop };
            }
            var last = code.Count > 0 ? code[^1] : null;
            // written once and read once, right after: the value stays on the stack
            if (x.Op == Get && last is { Op: Set } && last.A == x.A && x.A >= f.Params.Length && gets[x.A] == 1 && sets[x.A] == 1)
            {
                code.RemoveAt(code.Count - 1);
                continue;
            }
            // a value made only to be dropped is not made
            if (x.Op == Drop && last is { Op: Get or 0x41 or 0x42 or 0x43 or 0x44 })
            {
                code.RemoveAt(code.Count - 1);
                continue;
            }
            code.Add(x);
        }

        var map = new Dictionary<long, int>();
        var locals = new List<byte>();
        foreach (var i in code)
        {
            if (i.Op is not (Get or Set or Tee) || i.A < f.Params.Length) continue;
            if (!map.TryGetValue(i.A, out var to))
            {
                map[i.A] = to = f.Params.Length + locals.Count;
                locals.Add(f.Locals[(int)i.A - f.Params.Length]);
            }
        }
        f.Code = code.Select(i => i.Op is Get or Set or Tee && i.A >= f.Params.Length ? new Insn { Op = i.Op, A = map[i.A] } : i).ToList();
        f.Locals.Clear();
        f.Locals.AddRange(locals);
    }
}
