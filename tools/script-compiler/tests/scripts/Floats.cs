// Floats: arithmetic, comparisons with NaN, remainder, conversions in range. Bits are looked at through an object's position.
using UnityEngine;
using UdonSharp;

public class Floats : UdonSharpBehaviour
{
    float zero;

    void Show(float a, float b, float c) { transform.localPosition = new Vector3(a, b, c); }

    void Start()
    {
        float nan = zero / zero, inf = 1f / zero;
        float[] v = new float[] { 0f, -0f, 1f, -1f, 0.1f, -2.75f, 1e-40f, 16777217f, 123456.79f, -3e9f, nan, inf, -inf, 1e30f };
        for (int i = 0; i < v.Length; i++)
        {
            float a = v[i];
            Show(-a, +a, a * a);
            float c = a;
            Show(c++, ++c, c--);
            for (int j = 0; j < v.Length; j++)
            {
                float b = v[j];
                Show(a + b, a - b, a / b);
                Debug.Log("cmp " + i + " " + j + (a < b) + (a <= b) + (a > b) + (a >= b) + (a == b) + (a != b) + !(a < b));
                c = a; c += b; c *= 3; c -= 1;
                float d = a; d /= b;
                float e = a; e %= b;
                Show(c, d, e);
            }
        }
        Conversions();
        float x = 2f;
        x += 1; x = x * 2 - 1 / 2 + 1 / 2f;
        Show(x, 7 / 2, 'a' * 0.5f);
    }

    void Conversions()
    {
        float[] v = new float[] { 0f, 0.99f, 1.5f, 2.5f, 100.9f, 127.9f };
        for (int i = 0; i < v.Length; i++)
        {
            float f = v[i];
            Debug.Log("to " + (sbyte)f + " " + (byte)f + " " + (short)f + " " + (ushort)f + " " + (int)f + " " + (uint)f + " " + (long)f + " " + (ulong)f + " " + (int)(char)f);
            Debug.Log("neg " + (sbyte)-f + " " + (short)-f + " " + (int)-f + " " + (long)-f);
        }
        Debug.Log("large " + (uint)3e9f + " " + (long)-9e17f + " " + (ulong)9e18f + " " + (int)-2147483648f);
        float big = 3e9f;
        Debug.Log("large " + (uint)big + " " + (long)(big * -3e8f) + " " + (ulong)(big * 2e9f));
        int m = int.MaxValue; uint u = uint.MaxValue; long l = long.MinValue + 12345; ulong s = 1234567; byte b = 200; short h = -5; char c = 'z';
        Show(m, u, l);
        Show(s, b, h);
        Show(c, m + 0.5f, l * 2f);
    }
}
