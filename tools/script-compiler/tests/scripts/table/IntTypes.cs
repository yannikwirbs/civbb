// The other integer types in the formats a script writes: .NET prints them the same.
using UnityEngine;
using UdonSharp;

public class IntTypes : UdonSharpBehaviour
{
    void Start()
    {
        long[] longs = { 0L, 1L, -1L, 1000000L, long.MaxValue, long.MinValue };
        for (int i = 0; i < longs.Length; i++)
        {
            long l = longs[i];
            uint u = (uint)l;
            ulong w = (ulong)l;
            byte b = (byte)l;
            sbyte s = (sbyte)l;
            short h = (short)l;
            Debug.Log(l.ToString("D")); Debug.Log(l.ToString("X")); Debug.Log(l.ToString("N0"));
            Debug.Log(u.ToString("D")); Debug.Log(u.ToString("X")); Debug.Log(u.ToString("N0"));
            Debug.Log(w.ToString("D")); Debug.Log(w.ToString("X")); Debug.Log(w.ToString("N0"));
            Debug.Log(b.ToString("D")); Debug.Log(b.ToString("X")); Debug.Log(b.ToString("N0"));
            Debug.Log(s.ToString("D")); Debug.Log(s.ToString("X")); Debug.Log(s.ToString("N0"));
            Debug.Log(h.ToString("D")); Debug.Log(h.ToString("X")); Debug.Log(h.ToString("N0"));
            Debug.Log(l.ToString("x20")); Debug.Log(w.ToString("D25")); Debug.Log(s.ToString("x1")); Debug.Log(h.ToString("N"));
            Debug.Log(b.ToString("#,000000.00#")); Debug.Log(l.ToString("#,0.0")); Debug.Log(u.ToString("G") + i.ToString(""));
        }
    }
}
