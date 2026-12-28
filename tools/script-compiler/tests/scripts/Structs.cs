// Structs: in fields, arrays, locals, parameters, results, ref and out; methods that write this.
using UnityEngine;
using UdonSharp;

public struct Inner { public byte small; public Vector3 v; public string name; }

public struct Outer
{
    public Inner a;
    public short n;
    public Inner b;
    public int[] list;

    public Outer(int n)
    {
        a = new Inner(); b = new Inner(); list = new int[2]; this.n = (short)n;
        a.small = 7;
        if (n < 0) return;
        a.small = 9;
        Bump();
    }

    public void Bump() { n++; b.v.x += 1f; list[0] += n; }
    public int BumpTwice() { Bump(); Bump(); return n; }
    public int Sum() { return n + a.small + b.small + (int)b.v.x + list[0]; }
    public void Even(int k) { if (k > 0) { n += 2; Odd(k - 1); } }
    public void Odd(int k) { if (k > 0) { n += 3; Even(k - 1); } }
}

public class Structs : UdonSharpBehaviour
{
    public Vector3 inspector;
    public Outer field;
    public Inner[] inners;
    Vector3 start = new Vector3(1f, 2f, 3f);
    Outer[] many = new Outer[3];

    void Say(string at, Vector3 v) { Debug.Log(at); transform.localScale = v; }
    void Say(Inner i) { Say("inner " + i.small + " " + i.name, i.v); }

    static void Swap(ref Vector3 a, ref Vector3 b) { Vector3 t = a; a = b; b = t; }
    static bool Split(Vector3 v, out float x, out Inner rest) { x = v.x; rest = new Inner(); rest.v = v; rest.name = "rest"; return v.y > 0f; }
    static void Count(ref int n, ref byte b) { n += 300; b += (byte)n; }
    Inner Make(int k) { Inner i = new Inner(); i.small = (byte)k; i.v = Vector3.one * k; i.name = "made " + k; return i; }

    void Start()
    {
        Say("inspector", inspector);
        Say("start", start);
        for (int i = 0; i < inners.Length; i++) Say(inners[i]);
        Debug.Log("field " + field.n + field.a.small);

        Outer o = new Outer(5), p = o;
        Debug.Log("sums " + o.Sum() + " " + new Outer(-3).Sum() + " " + new Outer(-3).a.small);
        p.Bump();
        Debug.Log("copy " + o.n + " " + p.n + " " + o.list[0]);
        Debug.Log("twice " + p.BumpTwice() + " " + p.Sum());
        p.Even(4);
        Debug.Log("mutual " + p.n);

        for (int i = 0; i < many.Length; i++) many[i] = new Outer(i);
        many[1].Bump();
        many[2].b.v.y = 4.5f;
        many[2].b = many[1].b;
        many[2].b.name += "x";
        many[0] = many[2];
        many[0].a.v = new Vector3(3f, 2f, 1f);
        for (int i = 0; i < many.Length; i++) { Debug.Log("many " + many[i].Sum() + many[i].b.name); Say(many[i].a); Say(many[i].b); }

        Vector3 u = Vector3.up;
        Swap(ref u, ref start);
        Say("swapped", u); Say("swapped", start);
        Vector3[] vs = new Vector3[] { u, start };
        Swap(ref vs[0], ref vs[1]);
        Say("array", vs[0]); Say("array", vs[1]);
        Swap(ref field.a.v, ref many[1].b.v);
        Say(field.a); Say(many[1].b);

        if (Split(inspector, out float x, out Inner rest)) Say(rest);
        Split(-inspector, out x, out _);
        Say("split", new Vector3(x, 0f, 0f));
        int n = 5; field.a.small = 250;
        Count(ref n, ref field.a.small);
        Debug.Log("count " + n + " " + field.a.small);

        Say(Make(3)); Say("of a value", Make(4).v);
        Debug.Log("of a value " + Make(5).name + (int)Make(6).v.y);
        Vector3 c = default(Vector3), d = c = start;
        d.x = c.y = 8f;
        Say("chain", c); Say("chain", d);
        c += d; c *= 2f; c = -c / 3f;
        Say("operators", c);
        Debug.Log("equal " + (c == d) + (c != d) + (c == c));
        Say("chosen", n > 3 ? c : d);
        Say("chosen", n > 3000 ? Make(1).v : n > 300 ? Vector3.right : Vector3.left);
    }

    void Update()
    {
        field.n++;
        field.b.v += Vector3.one * Time.deltaTime;
        Say("frame " + field.n, field.b.v);
    }
}
