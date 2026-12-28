// DefaultExecutionOrder: lower numbers first, then as in world.json; inherited; events of objects keep world.json's order.
using UnityEngine;
using UdonSharp;

public class Order : UdonSharpBehaviour
{
    public string tag0;
    void OnEnable() { Debug.Log("on plain " + tag0); }
    void Start() { Debug.Log("start plain " + tag0); }
    void Update() { Debug.Log("update plain " + tag0); }
    void FixedUpdate() { Debug.Log("fixed plain " + tag0); }
    void LateUpdate() { Debug.Log("late plain " + tag0); }
    public override void PostLateUpdate() { Debug.Log("post plain " + tag0); }
    public override void Interact() { Debug.Log("interact plain " + tag0); }
}

[DefaultExecutionOrder(10)]
public class Last : UdonSharpBehaviour
{
    void OnEnable() { Debug.Log("on last"); }
    void Start() { Debug.Log("start last"); }
    void Update() { Debug.Log("update last"); }
    void FixedUpdate() { Debug.Log("fixed last"); }
    void LateUpdate() { Debug.Log("late last"); }
    public override void PostLateUpdate() { Debug.Log("post last"); }
    public override void Interact() { Debug.Log("interact last"); }
}

[DefaultExecutionOrder(-5)]
public class First : UdonSharpBehaviour
{
    void OnEnable() { Debug.Log("on first " + Who()); }
    void Start() { Debug.Log("start first " + Who()); }
    void Update() { Debug.Log("update first " + Who()); }
    void FixedUpdate() { Debug.Log("fixed first " + Who()); }
    void LateUpdate() { Debug.Log("late first " + Who()); }
    public override void PostLateUpdate() { Debug.Log("post first " + Who()); }
    public override void Interact() { Debug.Log("interact first " + Who()); }
    protected virtual string Who() => "itself";
}

public class Heir : First
{
    protected override string Who() => "heir";
}
