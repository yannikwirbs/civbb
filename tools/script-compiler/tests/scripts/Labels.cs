// Text into the host and out of it.
using UnityEngine;
using UnityEngine.UI;
using UdonSharp;

public class Labels : UdonSharpBehaviour
{
    public Text label;
    string first = "none";
    string[] kept = new string[3];
    int frame;

    void Start()
    {
        Debug.Log("empty [" + label.text + "]" + label.text.Length + (label.text == ""));
        label.text = "score: ";
        first = label.text;
    }

    void Update()
    {
        label.text += frame + ";";
        kept[frame % 3] = label.text;
        // strings every frame, so that there is something to collect
        string waste = "";
        for (int i = 0; i < 200; i++) waste += "waste " + i;
        Debug.Log(first + "|" + kept[0] + "|" + kept[1] + "|" + kept[2] + " " + label.text.Length + " " + waste.Length);
        if (frame == 2) { label.text = null; Debug.Log("[" + label.text + "]" + (label.text == null)); }
        if (frame == 3) { label.text = "smile \ud83d\ude00 done"; Debug.Log(label.text + label.text.Length + (label.text == "smile \ud83d\ude00 done")); }
        if (frame == 4) { label.text = ""; label.text += "x"; Debug.Log(label.text); }
        frame++;
    }
}
