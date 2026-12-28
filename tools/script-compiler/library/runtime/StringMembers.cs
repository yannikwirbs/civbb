// What System.String's methods do: found by name and parameter types, an instance as the first parameter.
// Comparison is by UTF-16 code unit (ADR 0302).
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

        public static int IndexOf(string s, string value, int start)
        {
            Need(value);
            if (start < 0 || start > s.Length) OutOfRange();
            for (int i = start; i <= s.Length - value.Length; i++)
                if (At(s, i, value)) return i;
            return -1;
        }

        public static int LastIndexOf(string s, char value)
        {
            for (int i = s.Length - 1; i >= 0; i--)
                if (s[i] == value) return i;
            return -1;
        }

        public static int LastIndexOf(string s, string value)
        {
            Need(value);
            for (int i = s.Length - value.Length; i >= 0; i--)
                if (At(s, i, value)) return i;
            return -1;
        }

        public static bool Contains(string s, char value) => IndexOf(s, value, 0) >= 0;

        public static bool Contains(string s, string value) => IndexOf(s, value, 0) >= 0;

        public static bool StartsWith(string s, char value) => s.Length > 0 && s[0] == value;

        public static bool StartsWith(string s, string value)
        {
            Need(value);
            return value.Length <= s.Length && At(s, 0, value);
        }

        public static bool EndsWith(string s, char value) => s.Length > 0 && s[s.Length - 1] == value;

        public static bool EndsWith(string s, string value)
        {
            Need(value);
            return value.Length <= s.Length && At(s, s.Length - value.Length, value);
        }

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
        static bool At(string s, int at, string value)
        {
            for (int i = 0; i < value.Length; i++)
                if (s[at + i] != value[i]) return false;
            return true;
        }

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
