// string.Equals, Base64 and GetComponent(typeof(T)).
using System;
using UnityEngine;
using UdonSharp;

public class Members : UdonSharpBehaviour
{
    public Gadget gadget;

    void Start()
    {
        string none = null, ab = "a" + gadget.letter;
        Debug.Log("equals " + ab.Equals("ab") + ab.Equals("aB") + ab.Equals(none) + string.Equals(ab, "ab")
            + string.Equals(none, null) + string.Equals(none, "") + String.Equals("", ab));

        byte[] data = new byte[8];
        for (int i = 0; i < data.Length; i++) data[i] = (byte)(251 - 37 * i);
        for (int n = 0; n <= data.Length; n++)
        {
            byte[] part = new byte[n];
            for (int i = 0; i < n; i++) part[i] = data[i];
            string text = Convert.ToBase64String(part);
            Debug.Log(Convert.ToBase64String(part, Base64FormattingOptions.None) == text);
            Debug.Log(n + " " + text);
            Show(Convert.FromBase64String(text));
        }
        Show(Convert.FromBase64String(" QU\tJD\r\nRA = = "));
        Show(Convert.FromBase64String("+/9="));
        Show(Convert.FromBase64String("AB=="));
        Show(Convert.FromBase64String("  "));

        Gadget g = (Gadget)GetComponent(typeof(Gadget));
        Gadget h = gameObject.GetComponent(typeof(Gadget)) as Gadget;
        UdonSharpBehaviour u = (UdonSharpBehaviour)gadget.GetComponent(typeof(Members));
        Debug.Log("script " + (g == null) + (h == null) + (u == null) + (g == h));
        if (g != null) Debug.Log(g.letter);
        Gadget there = (Gadget)gadget.GetComponent(typeof(Gadget));
        Debug.Log("there " + (there == gadget) + there.letter);

        Transform t = (Transform)GetComponent(typeof(Transform));
        MeshRenderer r = (MeshRenderer)GetComponent(typeof(MeshRenderer));
        Component c = gadget.GetComponent(typeof(MeshRenderer));
        Debug.Log("engine " + (t == transform) + (r == null) + (r == GetComponent<MeshRenderer>()) + (c == null)
            + (c == gadget.GetComponent<MeshRenderer>()));
    }

    void Show(byte[] bytes)
    {
        string all = bytes.Length + ":";
        for (int i = 0; i < bytes.Length; i++) all += " " + bytes[i];
        Debug.Log(all);
    }
}

public class Gadget : UdonSharpBehaviour
{
    public string letter = "b";
}
