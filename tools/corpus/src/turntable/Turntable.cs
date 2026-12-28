using UdonSharp;
using UnityEngine;

public class Turntable : UdonSharpBehaviour
{
    public bool turning = true;

    void Start()
    {
        Debug.Log("the turntable turns");
    }

    void Update()
    {
        if (turning)
        {
            transform.Rotate(Vector3.up, 45f * Time.deltaTime);
        }
    }
}
