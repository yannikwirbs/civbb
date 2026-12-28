// Attributes that only the editor reads change nothing.
using JetBrains.Annotations;
using UdonSharp;
using UnityEngine;
using UnityEngine.Serialization;

[AddComponentMenu("Tests/Attributes"), HelpURL("about:blank"), DisallowMultipleComponent]
[RequireComponent(typeof(Transform))]
[UdonBehaviourSyncMode(BehaviourSyncMode.None)]
public class Attributes : UdonSharpBehaviour
{
    [Header("One"), Header("Two"), Space, Space(4), Tooltip("t"), Min(0)] public int a = 1;
    [SerializeField, Range(0, 9), FormerlySerializedAs("old"), FormerlySerializedAs("older")] float b = 2f;
    [TextArea(1, 3), HideInInspector] public string c = "c";
    [ColorUsage(false, true)] public Color d = Color.white;

    [PublicAPI] public void Say() { Debug.Log(a + " " + b + " " + c + " " + d.r); }
    // the enum of the same name as an attribute
    [UsedImplicitly] void Start() { transform.Rotate(Vector3.up, 30f, Space.World); Say(); }
}
