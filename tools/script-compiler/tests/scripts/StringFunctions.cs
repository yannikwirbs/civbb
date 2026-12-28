// System.String's functions, over ordinary and edge cases; .NET's own are the reference.
using System;
using UnityEngine;
using UdonSharp;

public class StringFunctions : UdonSharpBehaviour
{
    // Nothing that .NET's culture-aware search treats otherwise than by code unit.
    string[] texts =
    {
        "", "a", "aaaa", "hello world", "  padded  ", "\t\n\u000b\u000c\r x \u0085\u00a0", "\u1680\u2000\u2005\u200a\u2028\u2029\u202f\u205f\u3000",
        "Ärger über Öl", "a\ud83d\ude00b", ",a,,b,", "no-separator", "a,b;c d"
    };
    string[] parts = { "", "a", "aa", "l", "lo wo", " ", ",", "über", "\ud83d\ude00", "hello world and more" };
    char[] units = { 'a', 'o', ' ', ',', 'Ä', 'z' };

    void Show(string name, string[] pieces)
    {
        string all = name + " " + pieces.Length + ":";
        for (int i = 0; i < pieces.Length; i++) all += "[" + pieces[i] + "]";
        Debug.Log(all);
    }

    string Text() { Debug.Log("receiver"); return "a-b"; }
    char Unit() { Debug.Log("argument"); return '-'; }

    void Start()
    {
        for (int k = 0; k < texts.Length; k++)
        {
            string s = texts[k];
            int n = s.Length;
            Debug.Log(k + " " + string.IsNullOrEmpty(s) + string.IsNullOrWhiteSpace(s));
            Debug.Log("[" + s.Trim() + "][" + s.TrimStart() + "][" + s.TrimEnd() + "]");
            for (int i = 0; i <= n; i += 1 + n / 5)
                Debug.Log("[" + s.Substring(i) + "][" + s.Substring(0, i) + "][" + s.Substring(i, (n - i) / 2) + "][" + s.Remove(i) + "][" + s.Remove(i, (n - i) / 2) + "][" + s.Insert(i, "+-") + "]");
            Debug.Log("[" + s.Substring(n) + s.Substring(n, 0) + s.Remove(0, 0) + s.Insert(n, "") + "]");
            for (int i = 0; i < parts.Length; i++)
            {
                string p = parts[i];
                Debug.Log(i + ": " + s.IndexOf(p) + " " + s.LastIndexOf(p) + " " + s.Contains(p) + s.StartsWith(p) + s.EndsWith(p)
                    + " " + s.IndexOf(p, n / 2) + " " + s.IndexOf(p, n));
                if (p != "") Debug.Log("[" + s.Replace(p, "") + "][" + s.Replace(p, "<>") + "][" + s.Replace(p, p) + "][" + s.Replace(p, null) + "]");
            }
            for (int i = 0; i < units.Length; i++)
            {
                char c = units[i];
                Debug.Log(c + ": " + s.IndexOf(c) + " " + s.LastIndexOf(c) + " " + s.IndexOf(c, n / 2) + " " + s.IndexOf(c, n) + " "
                    + s.Contains(c) + s.StartsWith(c) + s.EndsWith(c) + " [" + s.Replace(c, '_') + "]");
                string from = "";
                for (int at = n == 0 ? -1 : 0; at < n; at += 1 + n / 5) from += s.LastIndexOf(c, at) + " ";
                Debug.Log(from);
            }
            Show("one", s.Split(','));
            Show("two", s.Split(',', ';', ' '));
            Show("white", s.Split());
            Show("null", s.Split((char[])null));
            Show("none", s.Split(',', StringSplitOptions.None));
            Show("removed", s.Split(',', StringSplitOptions.RemoveEmptyEntries));
            Show("array", s.Split(new char[] { ' ', 'a' }, StringSplitOptions.RemoveEmptyEntries));
            Show("array all", s.Split(new char[] { 'a' }, StringSplitOptions.None));
            Debug.Log(string.Join("|", s.Split(',')) + string.Join("", s.Split('a')) + string.Join(null, s.Split(' ')));
            char[] copy = s.ToCharArray();
            string back = "";
            for (int i = 0; i < copy.Length; i++) back += copy[i];
            Debug.Log(copy.Length + " " + (back == s));
        }
        // Not white space to .NET. Culture-aware search skips them, so they are not among the texts above.
        string[] unseen = { "\u200b", "\ufeff", "\u200b x \ufeff", " \ufeff\u200b " };
        for (int i = 0; i < unseen.Length; i++)
            Debug.Log(i + " " + string.IsNullOrWhiteSpace(unseen[i]) + " [" + unseen[i].Trim() + "][" + unseen[i].TrimStart() + "][" + unseen[i].TrimEnd() + "] " + unseen[i].Split().Length);
        string nothing = null;
        Debug.Log("" + string.IsNullOrEmpty(nothing) + string.IsNullOrWhiteSpace(nothing) + string.Join(", ", new string[] { "a", null, "b" })
            + string.Join(", ", "x", "y") + string.Join(", ", new string[0]));
        Debug.Log(Text().IndexOf(Unit()));

        float zero = 0f;
        float[] floats = { 0f, -1f, float.MaxValue, float.MinValue, 1f / zero, -1f / zero, zero / zero };
        for (int i = 0; i < floats.Length; i++)
            Debug.Log("float " + i + " " + float.IsNaN(floats[i]) + float.IsInfinity(floats[i]) + float.IsPositiveInfinity(floats[i]) + float.IsNegativeInfinity(floats[i]));

        Debug.Log("with a context", this);
        Debug.LogWarning(5, gameObject);
        Debug.LogError(nothing, null);
    }
}
