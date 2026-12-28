// Format strings of numbers, read at compile time into the numbers the runtime's functions take (ADR 0282).
using System.Text.RegularExpressions;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

// Kind 'G': as ToString() does. 'F': decimal places (all of D, F, N and the custom shape). 'X' and 'x': hexadecimal.
readonly record struct NumberFormat(char Kind, int Min = 1, int Places = 0, int Optional = 0, bool Commas = false);

// A part of a format string: literal text, or the index of an argument with its own format.
readonly record struct Piece(string Text, int Index = -1, string Format = null);

static class Formats
{
    // What a concatenation, a hole or string.Format would box: the value itself.
    public static IOperation Unboxed(IOperation op)
    {
        while (op is IConversionOperation v && v.OperatorMethod == null && v.Type.SpecialType == SpecialType.System_Object) op = v.Operand;
        return op;
    }

    public static bool IsStringFormat(IOperation op) =>
        op is IInvocationOperation { TargetMethod: { Name: "Format", ContainingType.SpecialType: SpecialType.System_String } };

    // The values handed to string.Format, or null: an array of the caller's.
    public static List<IOperation> Arguments(IInvocationOperation i)
    {
        var list = new List<IOperation>();
        foreach (var a in i.Arguments.Skip(1))
            if (a.ArgumentKind == ArgumentKind.ParamArray && a.Value is IArrayCreationOperation array)
                list.AddRange(array.Initializer.ElementValues);
            else if (a.Value.Type is IArrayTypeSymbol) return null;
            else list.Add(a.Value);
        return list;
    }

    // The pieces of a format string of string.Format, or null: not well formed or not supported (alignment).
    public static List<Piece> Split(string s)
    {
        var pieces = new List<Piece>();
        if (s == null) return null;
        int at = 0;
        foreach (Match m in Regex.Matches(s, "\\{\\{|\\}\\}|\\{([0-9]{1,6})(:[^{}]*)?\\}|[^{}]+"))
        {
            if (m.Index != at) return null;
            at += m.Length;
            if (!m.Groups[1].Success) pieces.Add(new(m.Value is "{{" ? "{" : m.Value is "}}" ? "}" : m.Value));
            else pieces.Add(new(null, int.Parse(m.Groups[1].Value, System.Globalization.CultureInfo.InvariantCulture),
                m.Groups[2].Success ? m.Groups[2].Value[1..] : null));
        }
        return at == s.Length ? pieces : null;
    }

    // Each value of an enum once, with the name .NET 6 gives it. Of two names that is the one a binary search meets
    // after the runtime's quicksort, which is not stable and runs only on values out of order.
    public static IEnumerable<(ulong Value, string Name)> Names(INamedTypeSymbol t)
    {
        bool unsigned = t.EnumUnderlyingType.SpecialType is SpecialType.System_Byte or SpecialType.System_UInt16
            or SpecialType.System_UInt32 or SpecialType.System_UInt64;
        var all = t.GetMembers().OfType<IFieldSymbol>().Where(f => f.HasConstantValue)
            .Select(f => (Value: unsigned ? Convert.ToUInt64(f.ConstantValue) : unchecked((ulong)Convert.ToInt64(f.ConstantValue)), f.Name))
            .ToArray();
        if (all.Zip(all.Skip(1)).Any(p => p.First.Value > p.Second.Value)) Sort(all, 0, all.Length - 1);
        var values = all.Select(x => x.Value).ToArray();
        return values.Distinct().Select(v => all[Array.BinarySearch(values, v)]);
    }

    static void Sort((ulong Value, string Name)[] a, int left, int right)
    {
        while (left < right)
        {
            int middle = (left + right) / 2, last = left;
            (a[left], a[middle]) = (a[middle], a[left]);
            for (int i = left + 1; i <= right; i++)
                if (a[i].Value < a[left].Value) { last++; (a[i], a[last]) = (a[last], a[i]); }
            (a[left], a[last]) = (a[last], a[left]);
            if (last - 1 - left < right - last - 1) { Sort(a, left, last - 1); left = last + 1; }
            else { Sort(a, last + 1, right); right = last - 1; }
        }
    }

    public static bool Number(SpecialType t) => Integer(t) || t == SpecialType.System_Single;

    static bool Integer(SpecialType t) => t is SpecialType.System_SByte or SpecialType.System_Byte or SpecialType.System_Int16
        or SpecialType.System_UInt16 or SpecialType.System_Int32 or SpecialType.System_UInt32 or SpecialType.System_Int64
        or SpecialType.System_UInt64;

    // What format s means for a number of type t, or null: not supported.
    public static NumberFormat? Parse(string s, SpecialType t)
    {
        if (string.IsNullOrEmpty(s) || s == "G") return new('G');
        bool integer = Integer(t);
        var standard = Regex.Match(s, "^([A-Za-z])([0-9]{0,2})$");
        if (standard.Success)
        {
            var digits = standard.Groups[2].Value;
            int n = digits.Length == 0 ? -1 : int.Parse(digits, System.Globalization.CultureInfo.InvariantCulture);
            return standard.Groups[1].Value switch
            {
                "D" or "d" when integer => new('F', Min: Math.Max(1, n)),
                "F" or "f" => new('F', Places: n < 0 ? 2 : n),
                "N" or "n" => new('F', Places: n < 0 ? 2 : n, Commas: true),
                "X" when integer => new('X', Min: Math.Max(1, n)),
                "x" when integer => new('x', Min: Math.Max(1, n)),
                _ => null
            };
        }
        var custom = Regex.Match(s, "^(#,)?(0+)(\\.(?=[0#])(0*)(#*))?\\z");
        if (!custom.Success) return null;
        return new('F', custom.Groups[2].Length, custom.Groups[4].Length, custom.Groups[5].Length, custom.Groups[1].Success);
    }
}
