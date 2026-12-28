// Calls between scripts, their fields, GetComponent, references that are null, compared and stored.
using UnityEngine;
using UdonSharp;

public class Caller : UdonSharpBehaviour
{
    public Counter counter;
    public Counter missing;
    public GameObject thing;
    [SerializeField] private Transform other;
    Counter found;

    void Start()
    {
        Debug.Log("start caller " + counter.count + counter.Label());
        counter.Add(5);
        counter.count *= 2;
        counter.Add(by: 1);
        counter.back = this;
        Debug.Log("count " + counter.count + (counter.back == this) + (counter == missing) + (missing == null) + (counter != null));
        found = thing.GetComponent<Counter>();
        Debug.Log("found " + (found == counter) + (GetComponent<Counter>() == null) + (other.GetComponent<Caller>() == this));
        if (missing) Debug.Log("wrong");
        if (!missing && counter) Debug.Log("bool");
        Debug.Log("engine " + (thing == counter.gameObject) + (other == transform) + (counter.transform == thing.transform) + (gameObject == null) + (other.parent == null));
        counter.back.Told("from counter");
        Counter[] all = new Counter[] { counter, null, found };
        for (int i = 0; i < all.Length; i++) if (all[i] != null) all[i].Add(i, 3);
        Debug.Log(counter.Label());
    }

    public void Told(string what) { Debug.Log("told " + what); }

    void Update()
    {
        counter.Add(1);
        thing.SetActive(!thing.activeSelf);
        Debug.Log("active " + thing.activeSelf + thing.activeInHierarchy + counter.gameObject.activeSelf);
        other.position = counter.transform.position + Vector3.up * counter.count;
    }
}

public class Counter : UdonSharpBehaviour
{
    const int Step = 2;
    public int count = Step + 1;
    [HideInInspector] public Caller back;

    void Start() { Debug.Log("start counter " + count); }
    public void Add(int by, int times = Step) { for (int i = 0; i < times; i++) count += by; }
    public string Label() { return "<" + count + ">"; }
    void Update() { Debug.Log("update " + Label()); if (count > 60) back.Told("large"); }
}
