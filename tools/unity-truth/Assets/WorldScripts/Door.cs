//! A script with a value of every kind the inspector holds, for `WorldScriptsCase.cs`.
using UdonSharp;
using UnityEngine;

public enum Way
{
    In,
    Out,
    Both = 5,
}

public class Door : Moving
{
    public float speed = 1f;
    public int turns;
    public bool locked;
    public string label;
    public char mark;
    public Way way;
    public Vector3 slide;
    public Color tint;
    public Hop hop;
    [SerializeField] private float weight = 1f;
    public float[] stops;
    public GameObject[] parts;
    public Bell bell;
    public Transform hinge;
    public Object look;
    public Transform gone;
    public Mesh unseen;
    public Texture2D picture;
    public AudioClip chime;
    public Material spare;
    public Material same;
    public Object motion;
    [System.NonSerialized] public int passed;
    private int opened;

    void Start()
    {
        opened += turns;
        Debug.Log(label + " " + Easing.Double(speed + weight + step) + " " + opened);
    }

    public override void Interact()
    {
        bell.Ring();
    }
}
