// switch statements and expressions, and the patterns of them and of is.
using UnityEngine;
using UdonSharp;

public enum Mood { Calm, Happy, Angry = 10 }

public class Switch : UdonSharpBehaviour
{
    public string[] words;
    public Pet[] pets;
    int asked;

    int Ask(int i) { asked++; return i; }

    string Number(int n)
    {
        switch (Ask(n))
        {
            case 0:
                return "zero";
            case 1:
            case 2:
                return "low";
            default:
                return "other";
            case 3:
                return "three";
            case -1:
                break;
        }
        return "minus";
    }

    string Word(string s)
    {
        switch (s)
        {
            case "a": return "A";
            case "": return "empty";
            case null: return "null";
            case "bee": case "sea": return "letters";
            default: return "?";
        }
    }

    int Letter(char c, long big, Mood mood)
    {
        int r = 0;
        switch (c)
        {
            case 'x': r += 1; break;
            case 'y': r += 2; break;
        }
        switch (big)
        {
            case 1L << 40: r += 10; break;
            case -5: r += 20; break;
        }
        switch (mood)
        {
            case Mood.Happy: r += 100; break;
            case Mood.Angry: r += 200; break;
            default: r += 300; break;
        }
        return r;
    }

    void Start()
    {
        for (int n = -2; n < 5; n++) Debug.Log("number " + n + " " + Number(n));
        Debug.Log("asked " + asked);
        foreach (var w in words) Debug.Log("word " + Word(w));
        Debug.Log("word " + Word(null));
        Debug.Log("letter " + Letter('x', 1L << 40, Mood.Calm) + " " + Letter('y', -5, Mood.Happy) + " " + Letter('z', 0, Mood.Angry));

        int total = 0;
        for (int i = 0; i < 10; i++)
        {
            switch (i % 4)
            {
                case 0:
                    int shared;
                    shared = i;
                    total += shared;
                    break;
                case 1:
                    shared = 100;
                    total += shared;
                    continue;
                case 2:
                    switch (i)
                    {
                        case 2: total += 1000; break;
                        default:
                            for (int k = 0; k < 9; k++)
                            {
                                if (k == 3) break;
                                total += 5;
                            }
                            break;
                    }
                    break;
            }
            if (i == 8) break;
            total += 1;
        }
        Debug.Log("total " + total);

        for (int i = -1; i < 14; i++)
        {
            string s = Ask(i) switch
            {
                0 => "none",
                1 or 2 => "few",
                < 0 => "below",
                > 3 and <= 6 => "some",
                > 10 and not 12 => "many",
                var v when v % 2 == 0 => "even " + v,
                _ when i == 3 => "three",
                _ => "odd",
            };
            Debug.Log(i + " " + s);
        }
        Debug.Log("asked " + asked);

        float nan = 0f / Zero();
        float[] floats = new float[] { nan, -0f, 2.5f };
        foreach (var x in floats)
            Debug.Log("float " + (x is float.NaN) + (x is 0f) + (x is > 1f) + (x switch { float.NaN => 1, < 0.5f => 2, _ => 3 }));
        foreach (char c in "aZ3 ")
            Debug.Log("char " + (c is >= 'a' and <= 'z' or >= 'A' and <= 'Z') + (c is not ' ') + (c switch { '3' => Mood.Happy, > '3' => Mood.Angry, _ => Mood.Calm }));
        byte small = (byte)(200 + asked - asked);
        uint wide = 4000000000u + (uint)asked;
        Debug.Log("unsigned " + (small is > 100) + (wide is > 3000000000u));

        string name = words[0];
        string none = null;
        Debug.Log("is " + (name is "a") + (name is null) + (name is not null) + (none is null) + (none is not null) + (none is "") + (asked is 5));

        foreach (var pet in pets)
        {
            string kind = pet switch
            {
                Hound h when h.tricks > 2 => "clever " + h.tricks,
                Hound => "hound",
                null => "nobody",
                _ => "pet " + pet.age,
            };
            Debug.Log(kind + (pet is not Hound) + (pet is null) + (pet is not null));
            switch (pet)
            {
                case Hound h when h.age > 1: Debug.Log("old " + h.tricks); break;
                case Hound _: Debug.Log("young"); break;
                case null: Debug.Log("gone"); break;
                case var other: Debug.Log("else " + other.age); break;
            }
            if (pet is not Hound dog) continue;
            Debug.Log("dog " + dog.tricks);
        }
        Transform t = null;
        Debug.Log("engine " + (t is null) + (transform is not null));
    }

    float Zero() { return 0f; }
}

public class Pet : UdonSharpBehaviour { public int age; }
public class Hound : Pet { public int tricks; }
