// Format strings of numbers, read at compile time into the numbers the runtime's functions take (ADR 0282).
using System.Text.RegularExpressions;
using Microsoft.CodeAnalysis;

namespace Civbb.ScriptCompiler;

// Kind 'G': as ToString() does. 'F': decimal places (all of D, F, N and the custom shape). 'X' and 'x': hexadecimal.
readonly record struct NumberFormat(char Kind, int Min = 1, int Places = 0, int Optional = 0, bool Commas = false);

static class Formats
{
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
