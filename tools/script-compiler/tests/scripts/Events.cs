// What a player does to an object, and events by name.
using UnityEngine;
using UdonSharp;

public class Lamp : UdonSharpBehaviour
{
    public Door other;
    public int presses;
    string said = "";

    void Start() { Debug.Log("lamp starts"); }

    public override void Interact()
    {
        presses++;
        said += presses;
        Debug.Log("lamp " + said);
        other.SendCustomEvent("Toggle");
        other.SendCustomEvent(presses % 2 == 0 ? "Interact" : "Count");
        other.SendCustomEvent("NoSuch");
        other.SendCustomEvent("Hidden");
        other.SendCustomEvent("WithParameter");
        other.SendCustomEvent(null);
        SendCustomEvent("OnDrop");
        SendCustomEvent(nameof(Shared));
    }

    public override void OnDrop() { Debug.Log("lamp dropped"); }
    // the names are looked at again each time, also what an event makes of them
    public void Shared() { Debug.Log("lamp shared"); }
}

public class Door : UdonSharpBehaviour
{
    int count;

    void Start() { Debug.Log("door starts " + count); }
    public virtual void Toggle() { gameObject.SetActive(!gameObject.activeSelf); Debug.Log("door toggles"); }
    // a result is thrown away
    public Vector3 Count() { count++; Debug.Log("count " + count); return Vector3.one; }
    void Hidden() { Debug.Log("never"); }
    public void WithParameter(int n) { Debug.Log("never"); }
    void OnPickupUseDown() { Debug.Log("used, private"); }
    public override void OnPickupUseUp() { base.OnPickupUseUp(); Debug.Log("released"); }
}

public class SlidingDoor : Door
{
    public override void Toggle() { base.Toggle(); transform.localPosition += Vector3.up; Debug.Log("slides"); }
    public override void OnPickup() { Interact(); Debug.Log("sliding door taken"); }
}
