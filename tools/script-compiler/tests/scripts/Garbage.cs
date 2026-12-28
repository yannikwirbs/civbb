// Strings and arrays every frame, and fields of every shape that must outlive the collections.
using UnityEngine;
using UdonSharp;

public struct Entry { public int n; public string text; public int[] list; public Garbage owner; }

public class Garbage : UdonSharpBehaviour
{
    public Garbage friend;
    public string[] names;
    int frame;
    int[][] deep = new int[5][];
    Entry[] entries = new Entry[7];
    Entry single;
    string last = "none";
    int[] shared;
    int[] sharedToo;

    void Start()
    {
        for (int i = 0; i < deep.Length; i++) deep[i] = new int[] { i, i * i };
        for (int i = 0; i < names.Length; i++) names[i] = "name " + i;
        shared = new int[] { 42 };
        sharedToo = shared;
        single.text = "single " + names.Length;
        single.owner = this;
    }

    void Update()
    {
        string s = "";
        for (int i = 0; i < 4; i++) s += "part " + i + " of " + frame + ";";
        int[] scratch = new int[50];
        for (int i = 0; i < scratch.Length; i++) scratch[i] = i + frame;
        int k = frame % entries.Length;
        entries[k].n = scratch[7];
        entries[k].text = s;
        entries[k].list = scratch;
        entries[k].owner = friend;
        if (frame % 1000 == 0) { names[frame / 1000 % names.Length] = "changed " + frame; deep[frame / 1000 % 5] = new int[] { frame, -frame }; }
        last = s;
        frame++;
        if (frame % 25000 == 0 || frame == 5) Report();
    }

    void Report()
    {
        for (int i = 0; i < names.Length; i++) Debug.Log(names[i]);
        for (int i = 0; i < deep.Length; i++) Debug.Log("deep " + deep[i][0] + " " + deep[i][1]);
        for (int i = 0; i < entries.Length; i++)
        {
            if (entries[i].text == null) continue;
            int sum = 0;
            for (int j = 0; j < entries[i].list.Length; j++) sum += entries[i].list[j];
            Debug.Log("entry " + entries[i].n + entries[i].text + sum + (entries[i].owner == friend) + entries[i].owner.last);
        }
        sharedToo[0]++;
        Debug.Log("shared " + shared[0] + (shared == sharedToo) + single.text + (single.owner == this) + (friend.friend == this) + friend.single.text + last);
    }
}
