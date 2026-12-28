// Start and Update only on active objects: Start once, before the first Update, also when the object becomes active late.
using UnityEngine;
using UdonSharp;

public class Activity : UdonSharpBehaviour
{
    public GameObject sleeper;
    public GameObject parent;
    int frame;

    void Start()
    {
        Debug.Log("boss start");
        sleeper.SetActive(false);
    }

    void Update()
    {
        frame++;
        Debug.Log("frame " + frame);
        if (frame == 2) sleeper.SetActive(true);
        if (frame == 3) parent.SetActive(false);
        if (frame == 4) { parent.SetActive(true); sleeper.SetActive(false); }
        if (frame == 5) sleeper.SetActive(true);
    }
}

public class Both : UdonSharpBehaviour
{
    public string tag0;
    void Start() { Debug.Log("start " + tag0); }
    void Update() { Debug.Log("update " + tag0); }
}

public class OnlyStart : UdonSharpBehaviour
{
    public string tag0;
    void Start() { Debug.Log("only start " + tag0); }
}

public class OnlyUpdate : UdonSharpBehaviour
{
    public string tag0;
    void Update() { Debug.Log("only update " + tag0); }
}
