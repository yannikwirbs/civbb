using UdonSharp;
using UnityEngine;

public class Turntable : UdonSharpBehaviour
{
    void Start()
    {
        Debug.Log("the turntable turns");
    }

    void Update()
    {
        transform.Rotate(Vector3.up, 45f * Time.deltaTime);
    }
}
