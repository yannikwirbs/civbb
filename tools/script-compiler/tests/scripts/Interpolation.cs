// Interpolation, string.Format and the names of enums. Only floats whose text .NET and Unity's Mono agree on.
using System;
using UnityEngine;
using UdonSharp;

public class Interpolation : UdonSharpBehaviour
{
    enum Mode : byte { Off, On = 5, Last = 255 }
    enum Signed { Low = -2, Zero, One = 1 }
    enum Twice { A = 1, B = 1, C = 2, D = 2, E = 2, F = 3, G = 0, H = 3 }
    enum Wide : long { Small = 1, Big = 1L << 40 }
    enum Unsigned : ulong { Top = ulong.MaxValue, None = 0 }
    enum Nothing { }
    enum Mixed { P = 3, Q = 0, R = 3, S = -1, T = 0, U = 2, V = 2, W = -1, X = 3, Y = 1, Z = 1 }
    const string Fixed = "<{0}|{1:D3}>";
    const string Places = "F2";
    string unset;
    string empty = "";
    int calls;

    int Next() { calls++; Debug.Log("next " + calls); return calls; }

    void Start()
    {
        int n = -42; char c = 'q'; bool yes = true; long big = 1234567890123L; byte small = 200;
        Debug.Log($"");
        Debug.Log($"plain");
        Debug.Log($"{n}{c}{yes}{big}{small}{unset}{empty}{null}|");
        Debug.Log($"{unset}" + ($"{unset}" == "") + string.Format("{0}", unset).Length);
        Debug.Log($"{{{n}}} {{}} {c}}}{{");
        Debug.Log($@"a\b ""{n}""
{{c}}");
        Debug.Log($"{n:D5}|{n:X}|{small:x4}|{big:N0}|{n:000}|{0.5f}|{1.25f:F2}|{-3f}|{100f:N2}|{0.001f}|{2.5f:#,0.00}");
        Debug.Log($"outer {$"inner {n} {$"{yes}"}"} end");
        Debug.Log($"{(yes ? "a" : "b")} {n + 1} {(Mode)5}");

        Mode m = Mode.On;
        Debug.Log($"{m} {Mode.Off} {Mode.Last} {(Mode)7} " + m + (Mode)200);
        m++;
        Debug.Log(m.ToString() + " " + m);
        Signed s = Signed.Low;
        Debug.Log($"{s} {Signed.Zero} {(Signed)1} {(Signed)(-9)} {(Signed)9}");
        Debug.Log($"{Twice.A} {Twice.B} {Twice.C} {Twice.D} {Twice.E} {Twice.F} {Twice.G} {Twice.H} {(Twice)4}");
        Debug.Log($"{Wide.Small} {Wide.Big} {(Wide)3} {Unsigned.Top} {Unsigned.None} {(Unsigned)(ulong.MaxValue - 1)} {(Nothing)3}");
        Debug.Log($"{KeyCode.A} {KeyCode.Space}");
        Debug.Log($"{Mixed.P} {Mixed.Q} {Mixed.S} {Mixed.U} {Mixed.Y}");

        Debug.Log(string.Format("no holes {{}}"));
        Debug.Log(string.Format("{0}", n));
        Debug.Log(string.Format(Fixed, "x", 7));
        Debug.Log(string.Format("{1}{0}{1} {0:X2}", small, c));
        Debug.Log(string.Format("{2}{1}{0}", 1, 'b', Mode.On));
        Debug.Log(string.Format("{0}{1}{2}{3}{4}", n, yes, unset, big, 1.25f));
        Debug.Log(string.Format("{0:N1} {0:F0} {0:0.##}", 100f) + 3f.ToString(Places));

        Vector3 v = new Vector3(1f, 2.5f, -3f);
        Vector2 flat = new Vector2(0.5f, -100f);
        Quaternion q = new Quaternion(0f, 0.5f, -1f, 1f);
        Color color = new Color(1f, 0.5f, 0f);
        Debug.Log(v.ToString());
        Debug.Log($"{v} {flat} {q} {color}" + v + flat);
        Debug.Log(string.Format("{0} {1}", Vector3.one * 100f, color));
        Debug.Log(1.25f); Debug.Log(-3f); Debug.LogWarning("warn " + 7); Debug.LogError(0.5f); Debug.LogWarning(c); Debug.LogError(yes); Debug.LogWarning(big);

        Debug.Log($"{Next()} {Next()} {calls}");
        Debug.Log(string.Format("{1} {0} {1} {2}", Next(), Next(), calls));
        Debug.Log(string.Format("{0}", Next(), Next()));
        Debug.Log($"{n} {n = 5} {n++} {n}");
        string t = "x";
        t += $"{t}{t += "y"}{t}";
        Debug.Log(t);
    }
}
