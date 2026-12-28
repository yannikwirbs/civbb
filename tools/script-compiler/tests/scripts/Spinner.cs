// Moves and turns its object, makes some garbage each frame and logs a line now and then: also the module of the script host's tests.
using UnityEngine;
using UdonSharp;

public class Spinner : UdonSharpBehaviour
{
    public float speed = 1f;
    int frame;
    string[] trail = new string[4];

    void Start() { Debug.Log("spinner starts"); }

    void Update()
    {
        transform.localPosition += Vector3.right * speed * Time.deltaTime;
        transform.Rotate(Vector3.up, 90f * Time.deltaTime);
        trail[frame % trail.Length] = "frame " + frame;
        frame++;
        if (frame % 4 == 0) Debug.Log(trail[0] + ", " + trail[3]);
    }
}
