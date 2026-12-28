// Properties: auto ones, bodies, static ones, another script's, compound assignment and increment, evaluation once.
using UnityEngine;
using UdonSharp;

public class Properties : UdonSharpBehaviour
{
    public Box box;
    int calls;
    int stored;

    public int Auto { get; set; }
    public int Count { get; private set; } = 5;
    public string Name { get; set; } = "name";
    public Vector3 Point { get; set; }
    public int Twice => stored * 2;
    public int Value
    {
        get { calls++; return stored; }
        set { Debug.Log("set " + value); stored = value; }
    }
    static int Seven => 7;
    static int Eight { get { return Seven + 1; } }

    Box Other { get { Debug.Log("get other"); return box; } }

    void Start()
    {
        Auto = 3;
        Auto += 4;
        Count++;
        Name += "!";
        Point = new Vector3(1, 2, 3);
        Point += Vector3.one;
        transform.position = Point;
        Debug.Log("auto " + Auto + " " + Count + " " + Name + " " + (int)Point.y);
        Value = 10;
        Value += 5;
        Debug.Log("value " + Value + " " + Twice + " calls " + calls);
        int a = Value++;
        int b = ++Value;
        int c = Value = 30;
        int d = Auto += 2;
        Debug.Log("used " + a + " " + b + " " + c + " " + d + " " + Value + " calls " + calls);
        Debug.Log("static " + Seven + " " + Eight);

        box.Size = 4;
        box.Size += 3;
        int e = box.Size++;
        box.Label = "box";
        box.Inner.Size = box.Size * 2;
        Debug.Log("box " + e + " " + box.Size + " " + box.Label + " " + box.Inner.Size + " " + box.Total);
        Other.Size += 1;
        Other.Size++;
        int g = Other.Size = 100;
        Debug.Log("other " + g + " " + box.Size);
    }

    void Update()
    {
        Auto++;
        box.Size += Auto;
        Point = Point + Vector3.right;
        transform.position = Point;
        Debug.Log("update " + box.Total);
    }
}

public class Box : UdonSharpBehaviour
{
    public Box next;
    public int Size { get; set; } = 1;
    public string Label { get; set; }
    public Box Inner { get { return next == null ? this : next; } }
    public int Total => Size + (next != null ? next.Size : 0);
}
