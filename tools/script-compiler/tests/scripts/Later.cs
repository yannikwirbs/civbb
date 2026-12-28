// SendCustomEventDelayedSeconds and Frames: when each runs, in which order, from within one another, with names made at
// run time and with collections in between.
using UnityEngine;
using UdonSharp;
using VRC.Udon.Common.Enums;

public class Later : UdonSharpBehaviour
{
    public Bell bell;
    int frame, chain;

    void Start()
    {
        SendCustomEventDelayedFrames("Three", 3);
        SendCustomEventDelayedFrames(nameof(Two), 2, EventTiming.LateUpdate);
        SendCustomEventDelayedSeconds("Half", 0.025f);
        SendCustomEventDelayedSeconds("Now", 0f);
        SendCustomEventDelayedSeconds("Less", -1f, EventTiming.PostLateUpdate);
        SendCustomEventDelayedSeconds("NotANumber", 0f / 0f);
        SendCustomEventDelayedFrames("Zero", 0);
        SendCustomEventDelayedFrames("Negative", int.MinValue);
        SendCustomEventDelayedFrames("Nothing", 1);
        SendCustomEventDelayedFrames("Hidden", 1);
        SendCustomEventDelayedFrames(null, 1);
        SendCustomEventDelayedFrames("Chain", 1);
        SendCustomEvent("Two");
        Debug.Log("sent");
    }

    void FixedUpdate()
    {
        if (frame < 6) Debug.Log("fixed " + frame + " " + (Time.fixedDeltaTime == Time.deltaTime));
    }

    void Update()
    {
        frame++;
        int[] garbage = new int[300];
        garbage[0] = frame;
        if (frame % 3 == 0)
        {
            string name = "Ring" + (garbage[0] % 4);
            bell.SendCustomEventDelayedFrames(name, 1 + frame % 5);
            bell.SendCustomEventDelayedSeconds("Ring" + (frame % 2), 0.01f * (frame % 7));
        }
        if (frame < 6) Debug.Log("update " + frame);
    }

    void Say(string what) => Debug.Log(what + " " + frame);

    public void Three() => Say("three");
    public void Two() => Say("two");
    public void Half() => Say("half");
    public void Now() => Say("now");
    public void Less() => Say("less");
    public void NotANumber() => Say("nan");
    public void Zero() => Say("zero");
    public void Negative() => Say("negative");
    void Hidden() => Say("hidden");

    // Sends itself again: the next runs an update later, never in the same one.
    public void Chain()
    {
        Say("chain");
        if (++chain >= 4) return;
        SendCustomEventDelayedFrames("Chain", 0);
        SendCustomEventDelayedSeconds("Again", 0f);
    }

    public void Again() => Say("again");
}

public class Bell : UdonSharpBehaviour
{
    int rings;

    public void Ring0() => Debug.Log("ring0 " + rings++);
    public void Ring1() => Debug.Log("ring1 " + rings++);
    public void Ring2() => Debug.Log("ring2 " + rings++);
}
