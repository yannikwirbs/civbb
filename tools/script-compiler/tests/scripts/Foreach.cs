// foreach over arrays and strings: the array of the start, break and continue, converted variables, the collection once.
using UnityEngine;
using UdonSharp;

public struct Point { public int x; public float y; public string name; }

public class Foreach : UdonSharpBehaviour
{
    public int[] ints;
    public string[] names;
    public Item[] items;
    int[][] jagged = new int[][] { new int[] { 1, 2 }, new int[0], new int[] { 3, 4, 5 } };
    byte[] bytes = new byte[] { 200, 100 };
    int asked;

    int[] Ask() { asked++; return ints; }

    void Start()
    {
        int sum = 0;
        foreach (int x in Ask()) sum = sum * 10 + x;
        Debug.Log("ints " + sum + " asked " + asked);

        foreach (var x in ints)
        {
            if (x == 2) continue;
            if (x == 4) break;
            Debug.Log("kept " + x);
        }

        int[] a = ints;
        foreach (int x in a)
        {
            a = new int[] { 9, 9 };
            Debug.Log("first " + x + " " + a.Length);
        }

        string joined = "";
        foreach (string s in names) joined += "[" + s + "]";
        Debug.Log("names " + joined);

        var points = new Point[3];
        points[1].x = 7;
        points[2].y = 1.5f;
        points[2].name = "p";
        foreach (Point p in points) Debug.Log("point " + p.x + " " + p.y + " " + p.name);

        foreach (Item item in items) Debug.Log("item " + item.count);
        foreach (UdonSharpBehaviour b in items) Debug.Log("base " + (b is Special));
        foreach (Item item in items) item.count++;
        foreach (Special s in Specials()) Debug.Log("down " + s.count);

        foreach (var row in jagged)
        {
            int n = 0;
            foreach (var x in row)
            {
                if (x == 4) break;
                if (x == 1) continue;
                n += x;
            }
            Debug.Log("row " + row.Length + " " + n);
        }

        foreach (long x in ints) Debug.Log("long " + (x << 40));
        foreach (float x in bytes) Debug.Log("float " + x);
        foreach (byte x in ints) Debug.Log("byte " + (x + 1));
        foreach (int c in "az") Debug.Log("code " + c);
        foreach (char c in names[0]) Debug.Log("char " + c);
        foreach (var c in "") Debug.Log("never " + c);
        foreach (var x in new int[0]) Debug.Log("never " + x);

        for (int turn = 0; turn < 2; turn++)
            foreach (var x in ints)
            {
                int seen;
                if (x > 1) seen = x + turn;
                else continue;
                Debug.Log("turn " + seen);
            }
    }

    Item[] Specials() { return new Item[] { items[1] }; }
}

public class Item : UdonSharpBehaviour { public int count; }
public class Special : Item { }
