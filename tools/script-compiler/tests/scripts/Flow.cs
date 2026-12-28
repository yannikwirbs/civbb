// Control flow: loops, break and continue, early returns, ?: with values of several parts, recursion, short-circuits.
using UnityEngine;
using UdonSharp;

public class Flow : UdonSharpBehaviour
{
    int calls;

    bool Yes(string s) { calls++; Debug.Log("yes " + s); return true; }
    bool No(string s) { calls++; Debug.Log("no " + s); return false; }

    int Fib(int n) { return n < 2 ? n : Fib(n - 1) + Fib(n - 2); }

    int Find(int[] a, int x)
    {
        for (int i = 0; i < a.Length; i++)
            if (a[i] == x) return i;
        return -1;
    }

    string Name(int n)
    {
        if (n == 0) return "zero";
        else if (n < 0) { while (true) { n++; if (n > 5) return "was less " + n; } }
        do { n -= 3; if (n == 4) continue; if (n == 1) break; } while (n > 0);
        return "rest " + n;
    }

    void Early(int n) { if (n > 2) return; Debug.Log("small " + n); }

    void Start()
    {
        Debug.Log("fib " + Fib(15));
        Debug.Log("find " + Find(new int[] { 4, 5, 6 }, 6) + Find(new int[0], 1));
        for (int i = -2; i < 12; i++) { Debug.Log(Name(i)); Early(i); }

        for (int i = 0, j = 10; i < j; i++, j--)
        {
            if (i == 2) continue;
            for (int k = 0; ; k++) { if (k == i) break; if (k % 2 == 0) continue; Debug.Log("k " + i + k); }
        }
        int w = 0;
        while (w < 100) { w += 7; if (w == 49) break; }
        Debug.Log("w " + w);
        for (; ; ) { if (++w > 60) break; }
        Debug.Log("w " + w);

        if (Yes("a") && No("b") || Yes("c")) Debug.Log("one");
        if (No("d") && Yes("e")) Debug.Log("wrong"); else Debug.Log("two");
        if (Yes("f") || Yes("g")) Debug.Log("three");
        if (No("h") & Yes("i") | Yes("j") ^ Yes("k")) Debug.Log("wrong"); else Debug.Log("four");
        bool b = true; b &= No("l"); b |= Yes("m"); b ^= true;
        Debug.Log("calls " + calls + b + !b);

        for (int i = 0; i < 4; i++)
        {
            Quaternion q = i == 0 ? Quaternion.identity : i == 1 ? transform.localRotation : Quaternion.Euler(i, 2f, 3f);
            transform.localRotation = i % 2 == 0 ? q : q * q;
            Vector3 v = (i > 1 ? transform.position : Vector3.up) + (i > 2 ? Vector3.one : Vector3.zero);
            transform.position = v;
        }
        long l = calls > 0 ? 5 : 6L;
        uint u = 3;
        Debug.Log("mixed " + (calls > 100 ? l : u) + (calls > 0 ? 'x' : 'y') + (calls < 0 ? "never" : null) + ".");
    }
}
