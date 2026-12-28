// Numbers as text: integers as .NET prints them, floats as Unity's Mono does (ADR 0282).
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    // A number is digits d[0..n) with `point` of them before the decimal point; all further ones are zero.
    static class Numbers
    {
        // `min` digits before the point at least, `places` after it always and `optional` more when not zero.
        public static string Integer(long v, int min, int places, int optional, bool commas) =>
            v < 0 ? Whole(true, (ulong)(-v), min, places, optional, commas) : Whole(false, (ulong)v, min, places, optional, commas);

        public static string Unsigned(ulong v, int min, int places, int optional, bool commas) =>
            Whole(false, v, min, places, optional, commas);

        static string Whole(bool negative, ulong v, int min, int places, int optional, bool commas)
        {
            int n = 0;
            for (ulong rest = v; rest != 0; rest /= 10) n++;
            int[] d = new int[n];
            for (int i = n - 1; i >= 0; i--)
            {
                d[i] = (int)(v % 10);
                v /= 10;
            }
            return Layout(negative, d, n, n, min, places, optional, commas);
        }

        // v is already cut to its type's width.
        public static string Hex(ulong v, int min, bool lower)
        {
            int n = 1;
            for (ulong rest = v >> 4; rest != 0; rest >>= 4) n++;
            if (n < min) n = min;
            int p = Strings.New(n);
            for (int i = n - 1; i >= 0; i--)
            {
                int digit = (int)(v & 15);
                Store16(p + 8 + i * 2, digit < 10 ? '0' + digit : (lower ? 'a' : 'A') - 10 + digit);
                v >>= 4;
            }
            return String(p);
        }

        public static string General(float v)
        {
            string special = Special(v);
            if (special != null) return special;
            int n, point;
            int[] d = Seven(v, out n, out point);
            while (n > 0 && d[n - 1] == 0) n--;
            if (n == 0) return "0";
            int e = point - 1;
            if (e >= -4 && e <= 6) return Layout(v < 0f, d, n, point, 1, 0, n > point ? n - point : 0, false);
            return Layout(v < 0f, d, n, 1, 1, 0, n - 1, false) + (e < 0 ? "E-" : "E+") + Integer(e < 0 ? -e : e, 2, 0, 0, false);
        }

        public static string Fixed(float v, int min, int places, int optional, bool commas)
        {
            string special = Special(v);
            if (special != null) return special;
            int n, point;
            int[] d = Seven(v, out n, out point);
            return Layout(v < 0f, d, n, point, min, places, optional, commas);
        }

        static string Special(float v)
        {
            if (v != v) return "NaN";
            if (v - v != 0f) return v > 0f ? "Infinity" : "-Infinity";
            return null;
        }

        // The 7 digits of a finite float: its exact value, rounded a half away from zero.
        static int[] Seven(float v, out int n, out int point)
        {
            int bits = Bits(v), exponent = (bits >> 23) & 255;
            int m = bits & 0x7FFFFF;
            if (exponent != 0) m |= 0x800000; else exponent = 1;
            int e2 = exponent - 150;

            // The float is m * 2^e2: as digits, m * 5^-e2 with the point moved by -e2, or m * 2^e2. Limbs of 9 digits.
            int[] limbs = new int[13];
            limbs[0] = m;
            int used = 1;
            for (int left = e2 < 0 ? -e2 : e2; left > 0;)
            {
                int step = e2 < 0 ? 13 : 30;
                if (step > left) step = left;
                ulong by = 1;
                if (e2 < 0) for (int i = 0; i < step; i++) by *= 5;
                else by <<= step;
                ulong carry = 0;
                for (int i = 0; i < used; i++)
                {
                    ulong x = (ulong)limbs[i] * by + carry;
                    limbs[i] = (int)(x % 1000000000);
                    carry = x / 1000000000;
                }
                while (carry != 0)
                {
                    limbs[used++] = (int)(carry % 1000000000);
                    carry /= 1000000000;
                }
                left -= step;
            }

            // the first 8 digits decide: the 8th says up or down
            int[] d = new int[8];
            int total = 0;
            for (int i = used - 1; i >= 0; i--)
                for (int scale = 100000000; scale > 0; scale /= 10)
                {
                    int digit = limbs[i] / scale % 10;
                    if (total == 0 && digit == 0) continue;
                    if (total < 8) d[total] = digit;
                    total++;
                }
            point = total == 0 ? 0 : total - (e2 < 0 ? -e2 : 0);
            n = Round(d, total < 8 ? total : 8, 7, ref point);
            return d;
        }

        // Keeps `keep` digits, a half going away from zero; the new number of digits.
        static int Round(int[] d, int n, int keep, ref int point)
        {
            if (n <= keep) return n;
            if (keep < 0) return 0;
            if (d[keep] < 5) return keep;
            n = keep;
            while (n > 0 && d[n - 1] == 9) n--;
            if (n == 0)
            {
                d[0] = 1;
                point++;
                return 1;
            }
            d[n - 1]++;
            return n;
        }

        static string Layout(bool negative, int[] d, int n, int point, int min, int places, int optional, bool commas)
        {
            n = Round(d, n, point + places + optional, ref point);
            while (n > 0 && d[n - 1] == 0) n--;
            if (n == 0)
            {
                negative = false; // nothing is left of it: no minus
                point = 0;
            }
            int whole = point > min ? point : min;
            int shown = n - point > places ? n - point : places;
            int p = Strings.New((negative ? 1 : 0) + whole + (commas ? (whole - 1) / 3 : 0) + (shown > 0 ? shown + 1 : 0));
            int at = p + 8;
            if (negative) at = Put(at, '-');
            for (int k = 0; k < whole; k++)
            {
                if (commas && k > 0 && (whole - k) % 3 == 0) at = Put(at, ',');
                at = Put(at, Digit(d, n, point - whole + k));
            }
            if (shown > 0)
            {
                at = Put(at, '.');
                for (int k = 0; k < shown; k++) at = Put(at, Digit(d, n, point + k));
            }
            return String(p);
        }

        static int Digit(int[] d, int n, int i) => i >= 0 && i < n ? '0' + d[i] : '0';

        static int Put(int at, int unit)
        {
            Store16(at, unit);
            return at + 2;
        }
    }
}
