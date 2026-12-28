// Arrays: every element size, arrays of arrays, of structs, of strings; index types; compound assignment with side effects.
using UnityEngine;
using UdonSharp;

public class Arrays : UdonSharpBehaviour
{
    public int[] numbers;
    public string[] words;
    public Transform[] objects;
    public long[] unset;
    int[] fromInitialiser = { 3, 1, 2 };
    int at;

    int Next() { return at++; }
    int[] Same(int[] a) { Debug.Log("same"); return a; }

    int Sum(params int[] a) { int s = 0; for (int i = 0; i < a.Length; i++) s += a[i]; return s; }

    void Start()
    {
        Debug.Log("lengths " + numbers.Length + words.Length + objects.Length + unset.Length + fromInitialiser.Length);
        for (int i = 0; i < words.Length; i++) Debug.Log(words[i]);
        for (int i = 0; i < objects.Length; i++) if (objects[i] != null) objects[i].localPosition = Vector3.one * i; else Debug.Log("none " + i);

        bool[] b = new bool[5]; b[1] = true; b[3] = !b[0];
        byte[] y = new byte[5]; y[4] = 255; y[4]++; y[3]--;
        sbyte[] sb = new sbyte[3]; sb[1] = -128; sb[1]--;
        short[] s = new short[] { -1, 2, -32768 }; s[2]--;
        ushort[] us = new ushort[] { 65535, 2 }; us[0]++;
        char[] c = new char[] { 'a', 'é', '\u4e2d' };
        uint[] ui = new uint[] { 4000000000 };
        long[] l = new long[] { -5, 1L << 40 };
        ulong[] ul = new ulong[] { ulong.MaxValue };
        float[] f = new float[] { 1, 2.5f };
        Debug.Log("" + b[0] + b[1] + b[2] + b[3] + y[3] + " " + y[4] + " " + sb[1] + " " + s[0] + s[2] + " " + us[0] + " " + c[0] + c[1] + c[2] + " " + ui[0] + " " + l[0] + l[1] + " " + ul[0]);
        transform.localScale = new Vector3(f[0], f[1], f[(int)f[0]]);

        int[] a = new int[6];
        a[Next()] = Next();
        a[Next()] += Next() + a[0];
        a[Next()]++;
        --a[Next()];
        Same(a)[1] ^= 5;
        int got = a[2]++ + ++a[2];
        a[at - 1] = a[0] = 9;
        for (int i = 0; i < a.Length; i++) Debug.Log("a " + a[i]);
        Debug.Log("got " + got + " at " + at);
        int k = 1;
        a[k] = k = 4;
        a[k--] = k;
        Debug.Log("order " + a[1] + a[4] + a[3] + k);

        byte ib = 2; char ic = '\u0003'; uint iu = 4; long il = 5; ulong iul = 0; short ish = 1;
        Debug.Log("index " + a[ib] + a[ic] + a[iu] + a[il] + a[iul] + a[ish] + a[iu - 1]);
        int[] sized = new int[iu], sized2 = new int[il];
        Debug.Log("sized " + sized.Length + sized2.Length);

        int[][] deep = new int[3][];
        for (int i = 0; i < 3; i++) { deep[i] = new int[i + 1]; for (int j = 0; j <= i; j++) deep[i][j] = i * 10 + j; }
        deep[0] = deep[2];
        deep[0][1] = 77;
        Debug.Log("deep " + deep[2][1] + deep[1][1] + deep[0].Length + (deep[0] == deep[2]) + (deep[0] == deep[1]) + (deep[1] == null));
        string[][] names = new string[][] { new string[] { "x", null }, new[] { "y" } };
        Debug.Log("names " + names[0][0] + names[0][1] + names[1][0]);
        Debug.Log("params " + Sum() + " " + Sum(1) + " " + Sum(1, 2, 3) + " " + Sum(numbers));
    }
}
