// ?. and its chains, ?? and ??=, with the receiver evaluated once and the right side only when null.
using UnityEngine;
using UdonSharp;

public class Nulls : UdonSharpBehaviour
{
    public Link[] links;
    public string[] words;
    public Transform thing;
    GameObject spare;
    string name;
    int asked;
    int made;

    Link Ask(int i) { asked++; return links[i]; }

    string Make(string s) { made++; Debug.Log("made " + s); return s; }

    void Start()
    {
        for (int i = 0; i < links.Length; i++)
        {
            Link a = Ask(i);
            a?.Call("direct");
            a?.next?.Call("next");
            a?.next?.next?.Call("twice");
            a?.Count();
            Ask(i)?.Add(Make("arg").Length);
            string s = Ask(i)?.Name();
            Debug.Log("name " + (s ?? "none") + (a?.next == null) + (a?.Self() != null));
            Debug.Log("chain " + a?.next?.Self().Name() + "|" + a?.next?.Label + "|" + a?.tag + "|" + a?.words?[0]);
            a?.words?[1]?.ToString();
            Link deep = a?.next?.Self()?.next;
            Debug.Log("deep " + (deep == null) + a?.Pick(a?.next)?.Name());
        }
        Debug.Log("asked " + asked + " made " + made);

        Link none = null;
        none?.Call("never");
        none?.Add(Make("never").Length);

        foreach (var w in words) Debug.Log("or " + (w ?? Make("x")) + (w?.ToString() ?? "null"));
        Debug.Log("chain " + (words[1] ?? words[1] ?? words[2] ?? "last") + (words[1] ?? name ?? Make("end")));
        Debug.Log("script " + (links[1] ?? links[0] ?? links[2]).Name() + (links[0] ?? Ask(2)).Name() + asked);
        Debug.Log("engine " + ((spare ?? thing?.gameObject) == thing.gameObject) + (thing?.parent == null));
        thing?.LookAt(Vector3.one);
        thing?.gameObject.SetActive(false);
        spare?.SetActive(false);
        Debug.Log("active " + thing.gameObject.activeSelf);

        string local = null;
        local ??= Make("local");
        local ??= Make("never");
        Debug.Log("local " + local + (local ??= Make("never")));
        name ??= Make("field");
        name ??= Make("never");
        words[1] ??= Make("element");
        words[0] ??= Make("never");
        Debug.Log("set " + name + words[0] + words[1]);
        Link first = links[0];
        first.Text ??= Make("property");
        first.Text ??= Make("never");
        first.next.tag ??= Make("other");
        int k = 1;
        links[k++] ??= first.next;
        Debug.Log("links " + k + links[1].n + first.Text + first.sets + (links[1].Text ??= Make("used")) + made);
    }
}

public class Link : UdonSharpBehaviour
{
    public int n;
    public Link next;
    public string tag;
    public string[] words;
    public int sets;
    string text;

    public string Text { get { return text; } set { sets++; text = value; } }
    public string Label { get { return "label" + n; } }
    public void Call(string from) { Debug.Log("call " + from + " " + n); }
    public int Count() { Debug.Log("count " + n); return n; }
    public void Add(int k) { n += k; Debug.Log("add " + n); }
    public string Name() { return "link" + n; }
    public Link Self() { return this; }
    public Link Pick(Link other) { return other ?? this; }
}
