// Logs every int of the table in every format of its first line.
using UnityEngine;
using UdonSharp;

public class IntText : UdonSharpBehaviour
{
    public int[] values;

    void Start()
    {
        for (int i = 0; i < values.Length; i++)
        {
            int n = values[i];
            Debug.Log(n.ToString()); Debug.Log(n.ToString("D2")); Debug.Log(n.ToString("D5")); Debug.Log(n.ToString("X"));
            Debug.Log(n.ToString("X2")); Debug.Log(n.ToString("X4")); Debug.Log(n.ToString("x2")); Debug.Log(n.ToString("00"));
            Debug.Log(n.ToString("000")); Debug.Log(n.ToString("#,0")); Debug.Log(n.ToString("N0")); Debug.Log(n.ToString("F1"));
        }
    }
}
