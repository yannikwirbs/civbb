// OnEnable before Start, OnDisable during SetActive(false), also through a parent; an object that is off at first hears nothing.
using UnityEngine;
using UdonSharp;

public class Enabling : UdonSharpBehaviour
{
    public GameObject sleeper;
    public GameObject parent;
    int frame;

    void OnEnable()
    {
        Debug.Log("boss enabled");
        parent.SetActive(false); // before the scripts under it are told anything
    }

    void Start()
    {
        Debug.Log("boss start");
        Debug.Log("before off");
        sleeper.SetActive(false);
        Debug.Log("after off");
        sleeper.SetActive(false);
        Debug.Log("after off again");
    }

    void Update()
    {
        frame++;
        Debug.Log("frame " + frame);
        if (frame == 1) parent.SetActive(true);
        if (frame == 2) sleeper.SetActive(true);
        if (frame == 3) { parent.SetActive(false); Debug.Log("parent off"); }
        if (frame == 4) { parent.SetActive(true); Debug.Log("parent on"); sleeper.SetActive(false); }
        if (frame == 5) sleeper.SetActive(true);
    }
}

public class Watched : UdonSharpBehaviour
{
    public string tag0;
    void OnEnable() { Debug.Log("on " + tag0); }
    void OnDisable() { Debug.Log("off " + tag0); }
    void Start() { Debug.Log("start " + tag0); }
    void FixedUpdate() { Debug.Log("fixed " + tag0); }
    void Update() { Debug.Log("update " + tag0); }
}

// Switches another object from inside its own handlers.
public class Chained : UdonSharpBehaviour
{
    public GameObject other;
    void OnEnable() { Debug.Log("chain on"); other.SetActive(true); Debug.Log("chain on done"); }
    void OnDisable() { Debug.Log("chain off"); other.SetActive(false); Debug.Log("chain off done"); }
}

public class EnablingBase : UdonSharpBehaviour
{
    public string tag0;
    private void OnEnable() { Debug.Log("base on " + tag0); }
}

public class EnablingDerived : EnablingBase
{
    void LateUpdate() { Debug.Log("late " + tag0); }
}

// Comes before the script that switches its object on, so LateUpdate finds Start not yet run.
public class LateOnly : UdonSharpBehaviour
{
    void Start() { Debug.Log("late only start"); }
    void LateUpdate() { Debug.Log("late only"); }
}

public class OnlyOff : UdonSharpBehaviour
{
    void OnDisable() { Debug.Log("only off"); }
    void OnDestroy() { Debug.Log("destroyed"); }
}
