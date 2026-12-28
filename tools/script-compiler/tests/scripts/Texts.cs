// Strings: concatenation, equality, Length, indexer, text of integers, chars and bools, characters outside ASCII.
using UnityEngine;
using UdonSharp;

public class Texts : UdonSharpBehaviour
{
    public string given;
    string unset;
    const string Fixed = "fix" + "ed";
    enum Mode : byte { Off, On = 5, Last = 255 }
    Mode mode = Mode.On;

    void Start()
    {
        string s = "Größe " + given + "中😀";
        Debug.Log(s); Debug.Log(s.Length); Debug.Log(unset); Debug.Log(unset + unset); Debug.Log("" + unset + 'c');
        for (int i = 0; i < s.Length; i++) Debug.Log("char " + s[i] + (int)s[i]);
        Debug.Log("eq " + (s == given) + (Fixed == "fixed") + (given + "a" == "a" + given) + ("ab" + 1 == "ab1") + (unset == null) + (unset == "") + (string.Empty == "") + (s != null));
        string t = "x"; t += 1; t += 'y'; t += true; t += unset; t += t; t = t + t.Length;
        Debug.Log(t);
        Debug.Log(3.ToString() + (-3).ToString() + 'q'.ToString() + false.ToString() + t.ToString() + long.MinValue.ToString() + ulong.MaxValue + uint.MaxValue + (byte)7 + (sbyte)-7);
        Debug.Log(12L); Debug.Log('h'); Debug.Log(true); Debug.Log(ulong.MaxValue); Debug.Log(-1);
        Debug.Log("num " + (1 + 2) + 1 + 2 + ('a' + 1) + (char)('a' + 1));
        mode |= (Mode)2; mode++;
        Debug.Log("enum " + (int)mode + (mode == Mode.On) + (mode > Mode.Off) + (int)(mode ^ Mode.Last) + (int)~mode + (int)(mode + 250) + (Mode.Last - Mode.On));
        string built = "";
        for (int i = 0; i < 300; i++) built += (char)('a' + i % 26);
        Debug.Log(built);
    }
}
