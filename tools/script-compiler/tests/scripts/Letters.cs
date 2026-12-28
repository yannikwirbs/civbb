// ToLower and the comparisons that ignore case. Under the culture's four comparisons only plain letters stand, as .NET's
// side compares those by the PC's culture.
using System;
using UnityEngine;
using UdonSharp;

public class Letters : UdonSharpBehaviour
{
    string[] texts =
    {
        "", "a", "RTSP://Host/Video.MP4", "rtsp://host/video.mp4", "http://a/HTTP", "\u00c4rger", "\u00e4RGER",
        "\u041f\u0440\u0438\u0432\u0435\u0442", "\u043f\u0440\u0438\u0432\u0435\u0442", "[\\]^_`{|}@"
    };
    string[] parts = { "", "a", "rtsp://", "HTTP", "video.mp4", ".Mp4", "\u00e4rg", "GER", "\u043f\u0420\u0418", "@", "`" };

    void Show(string s, string p, StringComparison c)
    {
        int n = s.Length;
        Debug.Log((int)c + " " + s.StartsWith(p, c) + s.EndsWith(p, c) + s.Contains(p, c) + s.Equals(p, c) + string.Equals(s, p, c) + " "
            + s.IndexOf(p, c) + " " + s.IndexOf(p, n / 2, c) + " " + s.IndexOf(p, n / 3, n - n / 3, c) + " " + s.IndexOf(p, 0, n / 2, c) + " "
            + s.IndexOf(p, n, 0, c) + " " + s.LastIndexOf(p, c));
    }

    void Start()
    {
        for (int first = 0; first < 0x590; first += 64)
        {
            string block = "", same = "";
            for (int u = first; u < first + 64; u++)
            {
                string one = "" + (char)u;
                block += one;
                // .NET does not match U+03F4 with its lower case; here it matches (ADR 0308).
                if (u != 0x3f4) same += one.Equals(one.ToLowerInvariant(), StringComparison.OrdinalIgnoreCase) ? "1" : "0";
            }
            Debug.Log(first + " " + block + " " + block.ToLowerInvariant() + " " + same);
        }
        // Beyond the table: unchanged.
        string beyond = "";
        for (int u = 0x590; u < 0x59a; u++) beyond += (char)u;
        Debug.Log(beyond.ToLowerInvariant() == beyond);

        for (int i = 0; i < texts.Length; i++)
        {
            string s = texts[i];
            Debug.Log(s.ToLower() + " " + s.ToLowerInvariant() + " " + (s.ToLower() == s));
            for (int k = 0; k < parts.Length; k++)
                for (int c = 0; c < 6; c++) Show(s, parts[k], (StringComparison)c);
            for (int k = 0; k < texts.Length; k++)
                Debug.Log(s.Equals(texts[k], StringComparison.OrdinalIgnoreCase) + " " + string.Equals(s, texts[k], StringComparison.Ordinal));
        }
        string nothing = null;
        Debug.Log("" + string.Equals(nothing, nothing, StringComparison.Ordinal) + string.Equals(nothing, "", StringComparison.OrdinalIgnoreCase)
            + string.Equals("a", nothing, StringComparison.Ordinal) + "a".Equals(nothing, StringComparison.OrdinalIgnoreCase));
    }
}
