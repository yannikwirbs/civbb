// Array.IndexOf over every kind of element it takes, Array.CopyTo and ConstrainedCopy; .NET's own are the reference.
using System;
using UnityEngine;
using UdonSharp;

public enum Coin : byte { Heads, Tails, Edge }

public class ArraySearch : UdonSharpBehaviour
{
    string Ints(int[] a)
    {
        string all = "";
        for (int i = 0; i < a.Length; i++) all += a[i] + " ";
        return all;
    }

    void Start()
    {
        int[] ints = { 5, -1, 5, int.MinValue, 0 };
        for (int v = 0; v < ints.Length; v++)
            Debug.Log(Array.IndexOf(ints, ints[v]) + " " + Array.IndexOf(ints, ints[v], 1) + " " + Array.IndexOf(ints, ints[v], 1, 2));
        Debug.Log(Array.IndexOf(ints, 9) + " " + Array.IndexOf(new int[0], 0) + " " + Array.IndexOf(ints, 5, 5) + " "
            + Array.IndexOf(ints, 5, 5, 0) + " " + Array.IndexOf(ints, 5, 0, 0));

        ushort[] shorts = { 1, 65535, 3, 65535 };
        Debug.Log(Array.IndexOf(shorts, (ushort)65535) + " " + Array.IndexOf(shorts, (ushort)3) + " " + Array.IndexOf(shorts, (ushort)65535, 2) + " " + Array.IndexOf(shorts, (ushort)2));
        sbyte[] signed = { 1, 2, -1, -128, 127 };
        Debug.Log(Array.IndexOf(signed, (sbyte)-1) + " " + Array.IndexOf(signed, (sbyte)-128) + " " + Array.IndexOf(signed, (sbyte)127, 1, 4) + " " + Array.IndexOf(signed, (sbyte)0));
        byte[] bytes = { 0, 255, 128, 7, 255 };
        Debug.Log(Array.IndexOf(bytes, (byte)255) + " " + Array.IndexOf(bytes, (byte)7) + " " + Array.IndexOf(bytes, (byte)255, 2) + " " + Array.IndexOf(bytes, (byte)1));
        bool[] bools = { false, false, true };
        Debug.Log(Array.IndexOf(bools, true) + " " + Array.IndexOf(bools, false, 1) + " " + Array.IndexOf(bools, true, 0, 2));
        char[] chars = { 'a', '\u0431', '\uffff' };
        Debug.Log(Array.IndexOf(chars, '\uffff') + " " + Array.IndexOf(chars, '\u0431') + " " + Array.IndexOf(chars, 'b'));
        Coin[] coins = { Coin.Tails, Coin.Edge, Coin.Tails };
        Debug.Log(Array.IndexOf(coins, Coin.Edge) + " " + Array.IndexOf(coins, Coin.Tails, 1) + " " + Array.IndexOf(coins, Coin.Heads));

        string made = "tw";
        made += "o";
        string[] texts = { "one", "two", null, "two", "" };
        Debug.Log(Array.IndexOf(texts, made) + " " + Array.IndexOf(texts, made, 2) + " " + Array.IndexOf(texts, null) + " "
            + Array.IndexOf(texts, "") + " " + Array.IndexOf(texts, "three") + " " + Array.IndexOf(texts, made, 2, 1));

        ArraySearch[] scripts = { null, this, this };
        Debug.Log(Array.IndexOf(scripts, this) + " " + Array.IndexOf(scripts, null) + " " + Array.IndexOf(scripts, this, 2));
        Transform[] places = { transform, null };
        Debug.Log(Array.IndexOf(places, transform) + " " + Array.IndexOf(places, null) + " " + Array.IndexOf(places, transform, 1));

        int[] source = { 1, 2, 3 };
        int[] target = new int[6];
        source.CopyTo(target, 2);
        Debug.Log(Ints(target));
        target.CopyTo(target, 0);
        Array.Copy(target, 1, target, 2, 4);
        Debug.Log(Ints(target));
        Array.ConstrainedCopy(source, 1, target, 0, 2);
        Array.ConstrainedCopy(target, 0, target, 1, 4);
        Debug.Log(Ints(target));
        string[] names = new string[3];
        texts.CopyTo(new string[5], 0);
        new string[] { "x", "y" }.CopyTo(names, 1);
        Debug.Log(names[0] + names[1] + names[2]);
    }
}
