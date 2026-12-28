// Array.Copy: element sizes, structs, references across a collection, overlapping ranges.
using System;
using UnityEngine;
using UdonSharp;

public class ArrayCopy : UdonSharpBehaviour
{
    struct Pair { public byte small; public long big; public string name; }

    int[] numbers = { 1, 2, 3, 4, 5, 6, 7, 8 };
    string[] words;
    Pair[] pairs;
    int frame;

    void Show(string name, int[] a)
    {
        string all = name;
        for (int i = 0; i < a.Length; i++) all += " " + a[i];
        Debug.Log(all);
    }

    void Start()
    {
        int[] more = new int[10];
        Array.Copy(numbers, more, 8);
        Show("whole", more);
        Array.Copy(numbers, 5, more, 0, 3);
        Show("range", more);
        Array.Copy(numbers, 0, numbers, 2, 5);
        Show("up", numbers);
        Array.Copy(numbers, 3, numbers, 1, 5);
        Show("down", numbers);
        Array.Copy(numbers, more, 0);
        Array.Copy(numbers, 8, more, 10, 0);
        Show("nothing", more);

        bool[] flags = new bool[4];
        Array.Copy(new bool[] { true, false, true }, 0, flags, 1, 3);
        char[] chars = new char[3];
        Array.Copy("xyz".ToCharArray(), chars, 3);
        Debug.Log("" + flags[0] + flags[1] + flags[2] + flags[3] + chars[0] + chars[1] + chars[2]);

        string[] made = new string[4];
        for (int i = 0; i < 4; i++) made[i] = "word " + i;
        words = new string[5];
        Array.Copy(made, 1, words, 2, 3);
        var two = new Pair[2];
        two[0].small = 1; two[0].big = 1L << 40; two[0].name = "first" + 1;
        two[1].small = 2; two[1].big = -2; two[1].name = "second" + 2;
        pairs = new Pair[3];
        Array.Copy(two, 0, pairs, 1, 2);
    }

    void Update()
    {
        // What was copied is all that holds these now. 400 KB that nobody keeps: over the threshold, so the collector
        // runs after this frame and the next ones read what it moved, with the old places written over.
        int[] garbage = new int[100000];
        string junk = "junk " + frame++;
        string all = junk + garbage.Length;
        for (int i = 0; i < words.Length; i++) all += "," + words[i];
        for (int i = 0; i < pairs.Length; i++) all += "," + pairs[i].small + " " + pairs[i].big + " " + pairs[i].name;
        Debug.Log(all);
    }
}
