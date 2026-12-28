// What System.String's methods do: found by name and parameter types, an instance as the first parameter.
// Comparison is by UTF-16 code unit (ADR 0302); ignoring case, of the lower cases below U+0590 (ADR 0308).
using System;
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    static class StringMembers
    {
        public static bool IsNullOrEmpty(string s) => Address(s) == 0 || s.Length == 0;

        public static bool IsNullOrWhiteSpace(string s)
        {
            if (Address(s) == 0) return true;
            for (int i = 0; i < s.Length; i++)
                if (!IsSpace(s[i])) return false;
            return true;
        }

        public static string Substring(string s, int start) => Substring(s, start, s.Length - start);

        public static string Substring(string s, int start, int length)
        {
            if (start < 0 || length < 0 || length > s.Length - start) OutOfRange();
            if (length == s.Length) return s;
            int p = Strings.New(length);
            Copy(p + 8, Address(s) + 8 + start * 2, length * 2);
            return String(p);
        }

        public static int IndexOf(string s, char value) => IndexOf(s, value, 0);

        public static int IndexOf(string s, char value, int start)
        {
            if (start < 0 || start > s.Length) OutOfRange();
            for (int i = start; i < s.Length; i++)
                if (s[i] == value) return i;
            return -1;
        }

        public static int IndexOf(string s, string value) => IndexOf(s, value, 0);

        public static int IndexOf(string s, string value, int start) => IndexOf(s, value, start, StringComparison.Ordinal);

        public static int IndexOf(string s, string value, StringComparison comparison) => IndexOf(s, value, 0, comparison);

        public static int IndexOf(string s, string value, int start, StringComparison comparison) =>
            IndexOf(s, value, start, s.Length - start, comparison);

        public static int IndexOf(string s, string value, int start, int count, StringComparison comparison)
        {
            bool ignore = Ignores(comparison);
            Need(value);
            if (start < 0 || start > s.Length || count < 0 || count > s.Length - start) OutOfRange();
            for (int i = start; i <= start + count - value.Length; i++)
                if (At(s, i, value, ignore)) return i;
            return -1;
        }

        public static int LastIndexOf(string s, char value) => LastIndexOf(s, value, s.Length - 1);

        // Backwards from `start`.
        public static int LastIndexOf(string s, char value, int start)
        {
            if (s.Length == 0) return -1;
            if (start < 0 || start >= s.Length) OutOfRange();
            for (int i = start; i >= 0; i--)
                if (s[i] == value) return i;
            return -1;
        }

        public static int LastIndexOf(string s, string value) => LastIndexOf(s, value, StringComparison.Ordinal);

        public static int LastIndexOf(string s, string value, StringComparison comparison)
        {
            bool ignore = Ignores(comparison);
            Need(value);
            for (int i = s.Length - value.Length; i >= 0; i--)
                if (At(s, i, value, ignore)) return i;
            return -1;
        }

        public static bool Contains(string s, char value) => IndexOf(s, value, 0) >= 0;

        public static bool Contains(string s, string value) => IndexOf(s, value, 0) >= 0;

        public static bool Contains(string s, string value, StringComparison comparison) => IndexOf(s, value, 0, comparison) >= 0;

        public static bool StartsWith(string s, char value) => s.Length > 0 && s[0] == value;

        public static bool StartsWith(string s, string value) => StartsWith(s, value, StringComparison.Ordinal);

        public static bool StartsWith(string s, string value, StringComparison comparison)
        {
            bool ignore = Ignores(comparison);
            Need(value);
            return value.Length <= s.Length && At(s, 0, value, ignore);
        }

        public static bool EndsWith(string s, char value) => s.Length > 0 && s[s.Length - 1] == value;

        public static bool EndsWith(string s, string value) => EndsWith(s, value, StringComparison.Ordinal);

        public static bool EndsWith(string s, string value, StringComparison comparison)
        {
            bool ignore = Ignores(comparison);
            Need(value);
            return value.Length <= s.Length && At(s, s.Length - value.Length, value, ignore);
        }

        // Also the static form, where either may be null.
        public static bool Equals(string s, string value, StringComparison comparison)
        {
            bool ignore = Ignores(comparison);
            if (Address(s) == 0 || Address(value) == 0) return Address(s) == Address(value);
            return s.Length == value.Length && At(s, 0, value, ignore);
        }

        // s itself where nothing changes.
        public static string ToLower(string s)
        {
            int i = 0;
            while (i < s.Length && Lower(s[i]) == s[i]) i++;
            if (i == s.Length) return s;
            int p = Room(s.Length);
            Put(p + 8, s, 0, s.Length);
            for (; i < s.Length; i++) Store16(p + 8 + i * 2, Lower(s[i]));
            return String(p);
        }

        public static string ToLowerInvariant(string s) => ToLower(s);

        public static string[] Split(string s, char separator, StringSplitOptions options) =>
            Split(s, new char[] { separator }, options);

        public static string[] Split(string s, char[] separator) => Split(s, separator, StringSplitOptions.None);

        // Without separators, at white space.
        public static string[] Split(string s, char[] separator, StringSplitOptions options)
        {
            if (options != StringSplitOptions.None && options != StringSplitOptions.RemoveEmptyEntries)
                Trapper.At("string.Split: unsupported options");
            bool all = options == StringSplitOptions.None;
            int count = 0, start = 0;
            for (int i = 0; i <= s.Length; i++)
            {
                if (i < s.Length && !Separates(s[i], separator)) continue;
                if (all || i > start) count++;
                start = i + 1;
            }
            var pieces = new string[count];
            int k = 0;
            start = 0;
            for (int i = 0; i <= s.Length; i++)
            {
                if (i < s.Length && !Separates(s[i], separator)) continue;
                if (all || i > start) pieces[k++] = Substring(s, start, i - start);
                start = i + 1;
            }
            return pieces;
        }

        public static string Join(string separator, string[] value)
        {
            if (value == null) Trapper.At("string.Join: null reference");
            int between = separator == null ? 0 : separator.Length;
            long length = 0;
            for (int i = 0; i < value.Length; i++)
                length += (i > 0 ? between : 0) + (value[i] == null ? 0 : value[i].Length);
            int p = Room(length), at = p + 8;
            for (int i = 0; i < value.Length; i++)
            {
                if (i > 0) at = Put(at, separator, 0, between);
                if (value[i] != null) at = Put(at, value[i], 0, value[i].Length);
            }
            return String(p);
        }

        public static string Trim(string s) => Trimmed(s, true, true);

        public static string TrimStart(string s) => Trimmed(s, true, false);

        public static string TrimEnd(string s) => Trimmed(s, false, true);

        public static string Replace(string s, char old, char value)
        {
            int first = IndexOf(s, old, 0);
            if (first < 0 || old == value) return s;
            int p = Room(s.Length);
            Put(p + 8, s, 0, s.Length);
            for (int i = first; i < s.Length; i++)
                if (s[i] == old) Store16(p + 8 + i * 2, value);
            return String(p);
        }

        public static string Replace(string s, string old, string value)
        {
            Need(old);
            if (old.Length == 0) Trapper.At("string.Replace: empty old value");
            int with = value == null ? 0 : value.Length;
            int count = 0;
            for (int i = IndexOf(s, old, 0); i >= 0; i = IndexOf(s, old, i + old.Length)) count++;
            if (count == 0) return s;
            int p = Room(s.Length + (long)count * (with - old.Length)), at = p + 8, done = 0;
            for (int i = IndexOf(s, old, 0); i >= 0; i = IndexOf(s, old, done))
            {
                at = Put(at, s, done, i - done);
                if (with > 0) at = Put(at, value, 0, with);
                done = i + old.Length;
            }
            Put(at, s, done, s.Length - done);
            return String(p);
        }

        public static string Insert(string s, int start, string value)
        {
            Need(value);
            if (start < 0 || start > s.Length) OutOfRange();
            if (value.Length == 0) return s;
            int p = Room((long)s.Length + value.Length);
            int at = Put(p + 8, s, 0, start);
            at = Put(at, value, 0, value.Length);
            Put(at, s, start, s.Length - start);
            return String(p);
        }

        public static string Remove(string s, int start)
        {
            if (start < 0 || start > s.Length) OutOfRange();
            return Substring(s, 0, start);
        }

        public static string Remove(string s, int start, int count)
        {
            if (start < 0 || count < 0 || count > s.Length - start) OutOfRange();
            if (count == 0) return s;
            int p = Room(s.Length - count);
            int at = Put(p + 8, s, 0, start);
            Put(at, s, start + count, s.Length - start - count);
            return String(p);
        }

        public static char[] ToCharArray(string s)
        {
            var units = new char[s.Length];
            for (int i = 0; i < units.Length; i++) units[i] = s[i];
            return units;
        }

        static void OutOfRange() => Trapper.At("string: index out of range");

        static void Need(string s)
        {
            if (Address(s) == 0) Trapper.At("string: null reference");
        }

        // A new string's address.
        static int Room(long length)
        {
            if (length > int.MaxValue) Trapper.At("string too long");
            return Strings.New((int)length);
        }

        // Writes `count` units of s at the address `to`; the address behind them.
        static int Put(int to, string s, int start, int count)
        {
            if (count != 0) Copy(to, Address(s) + 8 + start * 2, count * 2);
            return to + count * 2;
        }

        // Whether value stands at `at`; it must fit.
        static bool At(string s, int at, string value, bool ignore)
        {
            for (int i = 0; i < value.Length; i++)
            {
                char a = s[at + i], b = value[i];
                if (a != b && (!ignore || Lower(a) != Lower(b))) return false;
            }
            return true;
        }

        // The odd comparisons ignore case. The others compare code units, whatever the culture.
        static bool Ignores(StringComparison comparison)
        {
            if ((int)comparison < 0 || (int)comparison > 5) Trapper.At("string: unknown comparison");
            return ((int)comparison & 1) != 0;
        }

        // The lower case of a letter below U+0590, as .NET's invariant culture has it (ADR 0308); anything else stays.
        static char Lower(char c)
        {
            if (c >= 'A' && c <= 'Z') return (char)(c + 32);
            if (c < '\u00c0') return c;
            // The last run that starts at or before c: a walk over all of them would cost a world its fuel.
            int low = 0, high = Cases.Length / 4;
            while (high - low > 1)
            {
                int middle = (low + high) / 2;
                if (Cases[middle * 4] <= c) low = middle;
                else high = middle;
            }
            int i = low * 4;
            if (c <= Cases[i + 1] && (c - Cases[i]) % Cases[i + 2] == 0) return (char)(c + Cases[i + 3]);
            return c;
        }

        // Runs of upper case letters, four units each: the first, the last, the step between them and what to add.
        const string Cases =
            "\u0041\u005a\u0001\u0020\u00c0\u00d6\u0001\u0020\u00d8\u00de\u0001\u0020\u0100\u012e\u0002\u0001\u0132\u0136\u0002\u0001\u0139\u0147\u0002\u0001" +
            "\u014a\u0176\u0002\u0001\u0178\u0178\u0001\uff87\u0179\u017d\u0002\u0001\u0181\u0181\u0001\u00d2\u0182\u0184\u0002\u0001\u0186\u0186\u0001\u00ce" +
            "\u0187\u0187\u0001\u0001\u0189\u018a\u0001\u00cd\u018b\u018b\u0001\u0001\u018e\u018e\u0001\u004f\u018f\u018f\u0001\u00ca\u0190\u0190\u0001\u00cb" +
            "\u0191\u0191\u0001\u0001\u0193\u0193\u0001\u00cd\u0194\u0194\u0001\u00cf\u0196\u0196\u0001\u00d3\u0197\u0197\u0001\u00d1\u0198\u0198\u0001\u0001" +
            "\u019c\u019c\u0001\u00d3\u019d\u019d\u0001\u00d5\u019f\u019f\u0001\u00d6\u01a0\u01a4\u0002\u0001\u01a6\u01a6\u0001\u00da\u01a7\u01a7\u0001\u0001" +
            "\u01a9\u01a9\u0001\u00da\u01ac\u01ac\u0001\u0001\u01ae\u01ae\u0001\u00da\u01af\u01af\u0001\u0001\u01b1\u01b2\u0001\u00d9\u01b3\u01b5\u0002\u0001" +
            "\u01b7\u01b7\u0001\u00db\u01b8\u01b8\u0001\u0001\u01bc\u01bc\u0001\u0001\u01c4\u01c4\u0001\u0002\u01c5\u01c5\u0001\u0001\u01c7\u01c7\u0001\u0002" +
            "\u01c8\u01c8\u0001\u0001\u01ca\u01ca\u0001\u0002\u01cb\u01db\u0002\u0001\u01de\u01ee\u0002\u0001\u01f1\u01f1\u0001\u0002\u01f2\u01f4\u0002\u0001" +
            "\u01f6\u01f6\u0001\uff9f\u01f7\u01f7\u0001\uffc8\u01f8\u021e\u0002\u0001\u0220\u0220\u0001\uff7e\u0222\u0232\u0002\u0001\u023a\u023a\u0001\u2a2b" +
            "\u023b\u023b\u0001\u0001\u023d\u023d\u0001\uff5d\u023e\u023e\u0001\u2a28\u0241\u0241\u0001\u0001\u0243\u0243\u0001\uff3d\u0244\u0244\u0001\u0045" +
            "\u0245\u0245\u0001\u0047\u0246\u024e\u0002\u0001\u0370\u0372\u0002\u0001\u0376\u0376\u0001\u0001\u037f\u037f\u0001\u0074\u0386\u0386\u0001\u0026" +
            "\u0388\u038a\u0001\u0025\u038c\u038c\u0001\u0040\u038e\u038f\u0001\u003f\u0391\u03a1\u0001\u0020\u03a3\u03ab\u0001\u0020\u03cf\u03cf\u0001\u0008" +
            "\u03d8\u03ee\u0002\u0001\u03f4\u03f4\u0001\uffc4\u03f7\u03f7\u0001\u0001\u03f9\u03f9\u0001\ufff9\u03fa\u03fa\u0001\u0001\u03fd\u03ff\u0001\uff7e" +
            "\u0400\u040f\u0001\u0050\u0410\u042f\u0001\u0020\u0460\u0480\u0002\u0001\u048a\u04be\u0002\u0001\u04c0\u04c0\u0001\u000f\u04c1\u04cd\u0002\u0001" +
            "\u04d0\u052e\u0002\u0001\u0531\u0556\u0001\u0030";

        static string Trimmed(string s, bool front, bool back)
        {
            int start = 0, end = s.Length;
            while (front && start < end && IsSpace(s[start])) start++;
            while (back && end > start && IsSpace(s[end - 1])) end--;
            return Substring(s, start, end - start);
        }

        static bool Separates(char c, char[] separator)
        {
            if (separator == null || separator.Length == 0) return IsSpace(c);
            for (int i = 0; i < separator.Length; i++)
                if (separator[i] == c) return true;
            return false;
        }

        // char.IsWhiteSpace of .NET.
        static bool IsSpace(char c) => c >= '\t' && c <= '\r' || c == ' ' || c == '\u0085' || c == '\u00a0' || c == '\u1680'
            || c >= '\u2000' && c <= '\u200a' || c == '\u2028' || c == '\u2029' || c == '\u202f' || c == '\u205f' || c == '\u3000';
    }
}
