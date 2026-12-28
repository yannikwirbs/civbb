// Inheritance: abstract and virtual members, two levels of override, base and new, fields and initialisers of a base,
// messages declared in a base, and calls through references typed as the base.
using UnityEngine;
using UdonSharp;

public class Inherit : UdonSharpBehaviour
{
    public Shape first;
    public Shape[] shapes;
    public Square square;

    void Start()
    {
        for (int i = 0; i < shapes.Length; i++)
        {
            Shape s = shapes[i];
            int got = 0, more = 10;
            s.Measure(2, ref more, out got);
            Debug.Log(s.Name() + " area " + s.Area() + " sides " + s.Sides + " hidden " + s.Hidden() + " m " + more + " " + got);
            s.Size += 2;
            s.Grow(1);
            Debug.Log("grown " + s.Size + " " + s.Description + " " + s.Count(4));
        }
        Shape found = GetComponent<Shape>();
        Debug.Log("found " + first.Name() + " " + found.Name());
        Debug.Log("square " + square.Hidden() + " " + square.Sides + " " + square.tag0 + square.Area());
        Rect r = square;
        Debug.Log("rect " + r.Hidden() + " " + r.Name() + " " + (r == square) + (first == square));
        square.Size = 9;
        Debug.Log("only get " + square.Size);
    }
}

public abstract class Shape : UdonSharpBehaviour
{
    public int scale = 1;
    public int tag0 = 17;
    public int size = 3;
    protected int updates;

    public abstract int Area();
    public abstract int Sides { get; }
    public virtual string Name() { return "shape"; }
    public virtual int Size { get { return size; } set { size = value; } }
    public virtual string Description { get { return "a " + Name(); } }
    public int Hidden() { return 1; }
    public void Grow(int by) { Size = Size + by * scale; }
    public virtual void Measure(int by, ref int more, out int got) { more += by; got = Area(); }
    public int Count(int n) { return n <= 0 ? Sides : Count(n - 1) + 1; }

    void Start() { Debug.Log("start " + Name() + " " + scale + " " + size); }
    void Update() { updates++; Debug.Log("shape update " + Name() + " " + updates); }
}

public class Rect : Shape
{
    int width = 2;
    public override int Area() { return width * Size * scale; }
    public override int Sides => 4;
    public override string Name() { return "rect"; }
    public new int Hidden() { return 2; }
}

public class Square : Rect
{
    public override int Area() { return Size * Size; }
    public override string Name() { return "square of a " + base.Name(); }
    public override int Size { get { return base.Size + 1; } }
    public override string Description { get { return base.Description + " with equal sides"; } }
    public override void Measure(int by, ref int more, out int got)
    {
        base.Measure(by * 2, ref more, out got);
        got += base.Area();
    }
    public new int Hidden() { return base.Hidden() + 10; }
    void Start() { Debug.Log("start square " + base.Size + " " + Size); }
}

public class Circle : Shape
{
    int radius = 5;
    public override int Area() { return 3 * radius * radius; }
    public override int Sides { get { return 0; } }
    public override int Size { get { return radius; } set { radius = value; base.Size = value * 2; } }
    public new void Update() { updates += 100; Debug.Log("circle update " + updates + " " + size); }
}

public class Plain : Shape
{
    public override int Area() { return 0; }
    public override int Sides => 1;
}
