// Static fields of scripts, structs and static classes: one of each for all instances, and they outlive the collections.
using UnityEngine;
using UdonSharp;

public struct Tally
{
    public int count;
    public string label;
    public static int made;
    public static readonly string Prefix = "tally ";
    public static Tally Zero { get; set; }
    public static Tally Of(string label) { made++; Tally t; t.count = made; t.label = Prefix + label; return t; }
    public void Add() { count++; }
}

public static class Shared
{
    public const int Size = 4;
    public static int calls;
    public static int[] slots = new int[Size];
    public static readonly int[] primes = { 2, 3, 5, 7 };
    public static string name = "shared";
    public static string log;
    public static Tally tally = Tally.Of("first");
    public static Tally[] tallies = new Tally[3];
    public static readonly Tally frozen = Tally.Of("frozen");
    public static float ratio = Size / 8f;
    public static long big = 1L << 40;
    public static bool flag;
    public static byte small = 250;
    public static Vector3 offset = new Vector3(1, 2, 3);
    public static Statics last;
    public static int Total { get; private set; } = 10;
    public static int Twice => Total * 2;

    public static void Count(int by) { calls++; Total += by; }
    public static string Name() { return name + " " + calls; }
    public static int Next(this int value) { return value + 1; }
}

public class Statics : UdonSharpBehaviour
{
    static int instances;
    static readonly string greeting = "hello";
    static string kept;
    static int[] held;
    public static int Seen { get; set; }
    public Statics friend;
    public int id;
    int frame;

    static int Bump() { return ++instances; }

    void Start()
    {
        int n = Bump();
        Shared.last = this;
        kept = greeting + " " + n;
        if (held == null) held = new int[] { 100, 200 };
        Debug.Log(kept + " " + instances + " " + Shared.name + Shared.Size + Shared.ratio + " " + Shared.big + Shared.flag);
        Debug.Log(Shared.tally.label + Shared.tally.count + " " + Shared.frozen.label + Shared.frozen.count + " made " + Tally.made);
    }

    void Update()
    {
        string s = "";
        for (int i = 0; i < 40; i++) s += "part " + i + " of " + frame + ";";
        int[] scratch = new int[40000]; // enough for a collection every other frame
        scratch[1] = frame;
        frame++;

        Shared.calls++;
        Shared.calls += 2;
        int before = Shared.small++;
        Shared.small += 3;
        Shared.big *= 3;
        Shared.flag = !Shared.flag;
        Shared.tally.count += 10;
        Shared.tally.Add();
        ++Shared.tally.count;
        Shared.frozen.Add();
        Shared.offset.x += 0.5f;
        Shared.slots[frame % Shared.Size] += id;
        Shared.slots[0]++;
        Shared.tallies[id].count++;
        Shared.tallies[id].label = "of " + id + " at " + frame;
        Shared.log = Shared.log + id;
        Tally t = Tally.Zero;
        t.count += id;
        t.label = "zero " + Shared.log;
        Tally.Zero = t;
        Seen += id;
        held[0]++;
        Shared.Count(id);
        Debug.Log("frame " + frame + " " + Shared.calls + " " + before + " " + Shared.small + " " + Shared.big + Shared.flag);
        Debug.Log(Shared.tally.count + " " + Shared.frozen.count + " " + Shared.offset.x + " " + Shared.primes[frame % 4].Next() + " " + Shared.Total + " " + Shared.Twice);
        Debug.Log(Shared.slots[0] + " " + Shared.slots[1] + " " + Shared.slots[2] + " " + Shared.slots[3] + " " + Shared.Name());
        Debug.Log(Shared.tallies[1].label + Shared.tallies[1].count + " " + Shared.tallies[2].label + Shared.tallies[2].count);
        Debug.Log(Shared.log + " " + Tally.Zero.label + " " + Tally.Zero.count + " " + Seen + " " + Statics.instances);
        Debug.Log(kept + held[0] + held[1] + greeting + Tally.Prefix + Shared.last.id + (Shared.last == friend) + scratch[1]);
    }
}
