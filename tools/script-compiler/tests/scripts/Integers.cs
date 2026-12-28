// Arithmetic, comparisons, shifts and conversions of every integer type (written by a small script, one method per type).
using UnityEngine;
using UdonSharp;

public class Integers : UdonSharpBehaviour
{
    void Start()
    {
        Sbyte();
        Byte();
        Short();
        Ushort();
        Int();
        Uint();
        Long();
        Ulong();
        Char();
    }

    void Sbyte()
    {
        sbyte[] v = new sbyte[] { -128, -1, 0, 1, 7, 127 };
        for (int i = 0; i < v.Length; i++)
        {
            sbyte a = v[i];
            Debug.Log("sbyte " + a + " " + (~a) + " " + (-a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            sbyte c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                sbyte b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }

    void Byte()
    {
        byte[] v = new byte[] { 0, 1, 7, 200, 255 };
        for (int i = 0; i < v.Length; i++)
        {
            byte a = v[i];
            Debug.Log("byte " + a + " " + (~a) + " " + (-a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            byte c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                byte b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }

    void Short()
    {
        short[] v = new short[] { -32768, -1, 0, 3, 32767 };
        for (int i = 0; i < v.Length; i++)
        {
            short a = v[i];
            Debug.Log("short " + a + " " + (~a) + " " + (-a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            short c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                short b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }

    void Ushort()
    {
        ushort[] v = new ushort[] { 0, 1, 9, 40000, 65535 };
        for (int i = 0; i < v.Length; i++)
        {
            ushort a = v[i];
            Debug.Log("ushort " + a + " " + (~a) + " " + (-a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            ushort c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                ushort b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }

    void Int()
    {
        int[] v = new int[] { int.MinValue, -7, -1, 0, 3, int.MaxValue };
        for (int i = 0; i < v.Length; i++)
        {
            int a = v[i];
            Debug.Log("int " + a + " " + (~a) + " " + (-a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            int c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                int b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0 && b != -1) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0 && b != -1) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }

    void Uint()
    {
        uint[] v = new uint[] { 0, 1, 7, 3000000000, uint.MaxValue };
        for (int i = 0; i < v.Length; i++)
        {
            uint a = v[i];
            Debug.Log("uint " + a + " " + (~a) + " " + (-a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            uint c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                uint b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }

    void Long()
    {
        long[] v = new long[] { long.MinValue, -70000000000, -1, 0, 3, long.MaxValue };
        for (int i = 0; i < v.Length; i++)
        {
            long a = v[i];
            Debug.Log("long " + a + " " + (~a) + " " + (-a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            long c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                long b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0 && b != -1) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0 && b != -1) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }

    void Ulong()
    {
        ulong[] v = new ulong[] { 0, 1, 7, 10000000000000000000, ulong.MaxValue };
        for (int i = 0; i < v.Length; i++)
        {
            ulong a = v[i];
            Debug.Log("ulong " + a + " " + (~a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            ulong c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                ulong b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }

    void Char()
    {
        char[] v = new char[] { '\0', 'a', 'z', '\uffff' };
        for (int i = 0; i < v.Length; i++)
        {
            char a = v[i];
            Debug.Log("char " + a + " " + (~a) + " " + (-a) + " " + (+a));
            Debug.Log("to " + (sbyte)a + " " + (byte)a + " " + (short)a + " " + (ushort)a + " " + (int)a + " " + (uint)a + " " + (long)a + " " + (ulong)a + " " + (int)(char)a);
            for (int s = 0; s < 70; s += 23) Debug.Log("shift " + (a << s) + " " + (a >> s));
            char c = a;
            Debug.Log("++ " + (int)c++ + " " + (int)c + " " + (int)++c + " " + (int)c-- + " " + (int)--c);
            c <<= 3; Debug.Log("<<= " + (int)c); c >>= 2; Debug.Log(">>= " + (int)c);
            for (int j = 0; j < v.Length; j++)
            {
                char b = v[j];
                Debug.Log("pair " + (a + b) + " " + (a - b) + " " + (a * b) + " " + (a & b) + " " + (a | b) + " " + (a ^ b));
                if (b != 0) Debug.Log("div " + (a / b) + " " + (a % b));
                Debug.Log("cmp " + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b));
                c = a; c += b; Debug.Log("+= " + (int)c); c -= a; c *= b; Debug.Log("*= " + (int)c);
                c |= a; c ^= b; Debug.Log("^= " + (int)c); c &= a; Debug.Log("&= " + (int)c);
                if (b != 0) { c = a; c /= b; Debug.Log("/= " + (int)c); c = a; c %= b; Debug.Log("%= " + (int)c); }
            }
        }
    }
}
