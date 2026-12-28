// System.Convert's Base64 as .NET does it: white space is skipped, anything else that does not fit gives null.
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    static class Base64
    {
        public static string To(byte[] data)
        {
            const string digits = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            int n = data.Length;
            int p = Strings.New((n + 2) / 3 * 4), at = p + 8;
            for (int i = 0; i < n; i += 3)
            {
                int bits = data[i] << 16;
                if (i + 1 < n) bits |= data[i + 1] << 8;
                if (i + 2 < n) bits |= data[i + 2];
                Store16(at, digits[bits >> 18]);
                Store16(at + 2, digits[(bits >> 12) & 63]);
                Store16(at + 4, i + 1 < n ? digits[(bits >> 6) & 63] : '=');
                Store16(at + 6, i + 2 < n ? digits[bits & 63] : '=');
                at += 8;
            }
            return String(p);
        }

        static int Digit(char c) => c >= 'A' && c <= 'Z' ? c - 'A' : c >= 'a' && c <= 'z' ? c - 'a' + 26
            : c >= '0' && c <= '9' ? c - '0' + 52 : c == '+' ? 62 : c == '/' ? 63 : -1;

        public static byte[] From(string s)
        {
            int n = 0, padding = 0;
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                if (c == ' ' || c == '\t' || c == '\r' || c == '\n') continue;
                if (c == '=') padding++;
                else if (padding > 0 || Digit(c) < 0) return null;
                n++;
            }
            if (n % 4 != 0 || padding > 2) return null;
            byte[] data = new byte[n / 4 * 3 - padding];
            int bits = 0, have = 0, at = 0;
            for (int i = 0; i < s.Length; i++)
            {
                int digit = Digit(s[i]);
                if (digit < 0) continue;
                bits = (bits << 6) | digit;
                have += 6;
                if (have < 8) continue;
                have -= 8;
                data[at++] = (byte)(bits >> have);
            }
            return data;
        }
    }
}
