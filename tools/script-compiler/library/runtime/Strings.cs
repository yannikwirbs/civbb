// String operations and integer formatting.
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    static class Strings
    {
        const int StringType = 8; // the word holding the string's type entry (src/Memory.cs)

        public static int New(int length) => Heap.Array(Load(StringType), 2, length);

        public static string Concat(string a, string b)
        {
            int pa = Address(a), pb = Address(b);
            int na = pa == 0 ? 0 : Load(pa + 4), nb = pb == 0 ? 0 : Load(pb + 4);
            if (nb == 0 && pa != 0) return a;
            if (na == 0 && pb != 0) return b;
            int p = New(na + nb);
            if (na != 0) Copy(p + 8, pa + 8, na * 2);
            if (nb != 0) Copy(p + 8 + na * 2, pb + 8, nb * 2);
            return String(p);
        }

        public static bool Equal(string a, string b)
        {
            int pa = Address(a), pb = Address(b);
            if (pa == pb) return true;
            if (pa == 0 || pb == 0) return false;
            int n = Load(pa + 4);
            if (n != Load(pb + 4)) return false;
            for (int i = 0; i < n * 2; i += 2)
                if (Load16(pa + 8 + i) != Load16(pb + 8 + i)) return false;
            return true;
        }

        // The host's text: its length first, then its units into a new string. Nothing collects in between.
        public static string FromHost(int h, int property)
        {
            int p = New(UnityEngine.Host.TextLength(h, property));
            UnityEngine.Host.ReadText(h, property, p + 8);
            return String(p);
        }

        public static string PlayerName(int player)
        {
            int p = New(UnityEngine.Host.PlayerNameLength(player));
            UnityEngine.Host.ReadPlayerName(player, p + 8);
            return String(p);
        }

        public static string FromChar(char c)
        {
            int p = New(1);
            Store16(p + 8, c);
            return String(p);
        }

        public static string FromBool(bool b) => b ? "True" : "False";

        public static string FromLong(long v) => v < 0 ? Digits((ulong)(-v), 1) : Digits((ulong)v, 0);

        public static string FromULong(ulong v) => Digits(v, 0);

        static string Digits(ulong v, int sign)
        {
            int n = sign + 1;
            for (ulong rest = v / 10; rest != 0; rest /= 10) n++;
            int p = New(n);
            if (sign != 0) Store16(p + 8, '-');
            for (int i = n - 1; i >= sign; i--)
            {
                Store16(p + 8 + i * 2, '0' + (int)(v % 10));
                v /= 10;
            }
            return String(p);
        }
    }
}
