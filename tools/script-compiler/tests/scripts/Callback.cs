// FieldChangeCallback: a write through another reference calls the property's setter when the value changes; through
// `this` it is a plain store. .NET cannot do that by itself, so what it should do is spelled out for it.
using UnityEngine;
using UdonSharp;

public struct Pair { public int a; public string b; public float c; }

public class Callback : UdonSharpBehaviour
{
    public Radio radio;

    void Start()
    {
        for (int k = 0; k < 3; k++)
        {
            int v = k / 2 + 1;
#if MANAGED
            if (radio.volume != v) radio.Volume = v;
#else
            radio.volume = v;
#endif
        }
        Debug.Log("volume " + radio.volume + " " + radio.changes);

        Debug.Log("add");
#if MANAGED
        if (radio.volume != radio.volume + 3) radio.Volume = radio.volume + 3;
        if (radio.volume != radio.volume + 0) radio.Volume = radio.volume + 0;
        int before = radio.volume; if (radio.volume != before + 1) radio.Volume = before + 1;
        int after = radio.volume + 1; if (radio.volume != after) radio.Volume = after;
        int set = 20; if (radio.volume != set) radio.Volume = set;
#else
        radio.volume += 3;
        radio.volume += 0;
        int before = radio.volume++;
        int after = ++radio.volume;
        int set = radio.volume = 20;
#endif
        Debug.Log("used " + before + " " + after + " " + set + " " + radio.volume);

        string[] names = { null, "", "on", "o" + "n" };
        foreach_(names);

        Pair p = new Pair();
        p.a = 1;
        p.b = "x";
        for (int k = 0; k < 2; k++)
        {
#if MANAGED
            if (radio.pair.a != p.a || radio.pair.b != p.b || radio.pair.c != p.c) radio.Pair = p;
#else
            radio.pair = p;
#endif
        }
        p.c = 2f;
#if MANAGED
        if (radio.pair.a != p.a || radio.pair.b != p.b || radio.pair.c != p.c) radio.Pair = p;
#else
        radio.pair = p;
#endif
        Debug.Log("pair " + radio.pair.a + radio.pair.b + (int)radio.pair.c + " " + radio.changes);

        Radio loud = (Radio)GetComponent<Radio>();
#if MANAGED
        if (loud.volume != 2) loud.Volume = 2;
#else
        loud.volume = 2;
#endif
        radio.Own(7);
        Debug.Log("own " + radio.volume + " " + radio.changes);
    }

    void foreach_(string[] names)
    {
        for (int i = 0; i < names.Length; i++)
        {
#if MANAGED
            if (radio.station != names[i]) radio.Station = names[i];
#else
            radio.station = names[i];
#endif
        }
    }
}

public class Radio : UdonSharpBehaviour
{
    [FieldChangeCallback(nameof(Volume))] public int volume;
    [FieldChangeCallback(nameof(Station))] public string station = "off";
    [FieldChangeCallback("Pair")] public Pair pair;
    public int changes;

    public virtual int Volume
    {
        set { Debug.Log("volume " + volume + " to " + value); volume = value; changes++; }
        get { return volume; }
    }

    public string Station { set { Debug.Log("station " + (station == null) + station + " to " + (value == null) + value); station = value; } }

    public Pair Pair { private get { return pair; } set { Debug.Log("pair to " + value.a + value.b); this.pair = value; changes++; } }

    public void Own(int v) { volume = v; this.volume += 1; volume++; pair.a = 5; }
}

public class Loud : Radio
{
    public override int Volume { set { Debug.Log("loud " + value); base.Volume = value * 10; } }
}
