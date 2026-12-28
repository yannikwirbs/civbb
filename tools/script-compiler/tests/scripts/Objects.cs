// Values of type object: boxes of numbers, enums and structs, references as they are, the tests and casts that tell
// them apart, and boxes that outlive the collections.
using UnityEngine;
using UdonSharp;

public enum Hue : byte { None, Red, Green }

public struct Duplet
{
    public int n;
    public string s;
}

public struct Named
{
    public int n;
    public override string ToString() { object o = (short)n; return "named " + o; }
}

public class Objects : UdonSharpBehaviour
{
    public Objects friend;
    public int id;
    object held;
    object[] slots = new object[12];
    static object shared = 7;
    static readonly object[] fixedOnes = { 1, "two", 3.5f, null };
    object initial = 'x';
    int frame;

    object Box(int n) { return n; }
    object Same(object o) => o;
    int Unbox(object o) => (int)o;
    void Out(out object o) { o = 3L; }

    void Start()
    {
        slots[0] = 42;
        slots[1] = 1.5f;
        slots[2] = true;
        slots[3] = 'c';
        slots[4] = 1L << 40;
        slots[5] = Hue.Green;
        slots[6] = new Vector3(1, 2, 3);
        Duplet p;
        p.n = id;
        p.s = "pair of " + id;
        slots[7] = p;
        slots[8] = "text";
        slots[9] = this;
        slots[10] = new int[] { 5, 6 };
        slots[11] = transform;
        for (int i = 0; i < slots.Length; i++) Describe(slots[i]);
        Describe(null);
        Describe(Box(-1));
        Describe(Same("same"));
        Describe(initial);
        Describe(shared);
        foreach (object o in fixedOnes) Describe(o);
        object made;
        Out(out made);
        Describe(made);
        Describe(new string[] { "a" });
        Describe(new object[] { 1, 2 });
        Describe(new float[2]);
        Describe(friend);
        Transform none = null;
        object nothing = none;
        Debug.Log("engine null " + (nothing == null) + (nothing is object));
        Transform back = (Transform)nothing;
        Debug.Log("back " + (back == null));

        Named named;
        named.n = 3;
        Describe(named);
        Describe((byte)200);
        Describe((sbyte)-3);
        Describe((ushort)65535);
        Describe(4000000000u);
        Describe(18000000000000000000ul);
        Describe((Hue)9);
        Debug.Log((object)new int[1][]);
        Describe(new Duplet[1]);
        Debug.LogWarning(slots[1]);
        Debug.LogError(Box(5));
        Debug.Log(Hue.Red);
        Debug.Log(new Vector3(1, 2, 3));
        string word = null;
        Debug.Log(word + "|" + (object)word + "|");

        Debug.Log("casts " + Unbox(slots[0]) + " " + (float)slots[1] + " " + (bool)slots[2] + " " + (char)slots[3] + " " + (long)slots[4]);
        Debug.Log("casts " + (Hue)slots[5] + " " + ((Vector3)slots[6]).y + " " + ((Duplet)slots[7]).s + " " + (string)slots[8]);
        Debug.Log("casts " + ((Objects)slots[9]).id + " " + ((int[])slots[10])[1] + " " + (((Transform)slots[11]) == transform));
        Debug.Log("base " + (slots[9] is UdonSharpBehaviour) + ((UdonSharpBehaviour)slots[9] == this));
        string no = null;
        object empty = no;
        Debug.Log("null " + (empty == null) + (empty is string) + ((string)empty == null) + ((empty as string) == null) + ((Objects)empty == null));
        foreach (int n in new object[] { 1, 2 }) Debug.Log("element " + n);

        object a = 5, b = 5, same = a;
        Debug.Log("boxes " + (a == b) + (a == same) + (a != b));
        object x = "lit", y = "lit";
        Debug.Log("literals " + (x == y) + (x == (object)"lit"));
        object maybe = null;
        maybe ??= 9;
        object other = maybe ?? 10;
        object third = Pick(false) ?? friend;
        object fourth = gameObject ?? Pick(true);
        Debug.Log("coalesced " + (int)maybe + (int)other + (third is Objects) + (fourth == null) + (fourth is string));
        object chosen = id > 1 ? (object)id : "one";
        Debug.Log("chosen " + (chosen is int) + (chosen is string));
    }

    object Pick(bool some) => some ? "some" : null;

    void Describe(object o)
    {
        Debug.Log("[" + o + "]" + $"<{o}>" + string.Format("({0}{1})", o, 1));
        Debug.Log(o);
        if (o != null) Debug.Log(o.ToString() + " is its text");
        if (o == null) Debug.Log("null");
        if (o is object) Debug.Log("object");
        if (o is int) Debug.Log("int " + (int)o);
        if (o is int n && n > 0) Debug.Log("positive " + n);
        if (o is float f) Debug.Log("float " + f);
        if (o is string s) Debug.Log("string " + s.Length + s);
        if (o is long l) Debug.Log("long " + l);
        if (o is Duplet p) Debug.Log("pair " + p.n + p.s);
        if (o is Vector3 v) Debug.Log("vector " + v.x + v.z);
        if (o is int[] ints) Debug.Log("ints " + ints.Length);
        if (o is float[]) Debug.Log("floats");
        if (o is string[] strings) Debug.Log("strings " + strings[0]);
        if (o is object[] objects && !(o is string[])) Debug.Log("objects " + objects.Length);
        if (o is uint) Debug.Log("uint");
        if (!(o is char c)) Debug.Log("no char");
        else Debug.Log("char " + c);
        Objects script = o as Objects;
        if (script != null) Debug.Log("script " + script.id);
        Debug.Log("as " + ((o as string) != null) + ((o as int[]) != null));
        Debug.Log(o is bool or Hue ? "bool or kind" : "neither");
        switch (o)
        {
            case null: Debug.Log("case null"); break;
            case int k when k > 10: Debug.Log("big " + k); break;
            case int k: Debug.Log("case int " + k); break;
            case Hue hue: Debug.Log("case hue " + hue); break;
            case bool _: Debug.Log("case bool"); break;
            case Objects q: Debug.Log("case script " + q.id); break;
            case string _: Debug.Log("case string"); break;
            default: Debug.Log("case other"); break;
        }
        Debug.Log(o switch { char ch => "char " + ch, float g => "float " + g, not null => "something", _ => "nothing" });
    }

    void Update()
    {
        int[] scratch = new int[40000]; // enough for a collection every other frame
        scratch[1] = frame;
        frame++;
        held = frame;
        shared = "shared " + frame;
        slots[0] = (int)slots[0] + 1;
        object pair = slots[7];
        Duplet p = (Duplet)pair;
        p.n += frame;
        p.s += ".";
        slots[7] = p;
        Debug.Log("frame " + (int)held + " " + (string)shared + " " + (int)slots[0] + " " + ((Duplet)slots[7]).n + ((Duplet)slots[7]).s + ((Duplet)pair).n);
        Debug.Log("still " + (float)slots[1] + " " + (long)slots[4] + " " + ((Vector3)slots[6]).z + " " + ((int[])slots[10])[0] + (string)fixedOnes[1] + (char)initial);
    }
}
