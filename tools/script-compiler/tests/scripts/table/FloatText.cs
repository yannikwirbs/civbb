// Logs every float of the table in every format of its first line, some floats a frame.
using UnityEngine;
using UdonSharp;

public class FloatText : UdonSharpBehaviour
{
    public float[] values;
    public int[] special; // per value: 0 it is as given, 1 NaN, 2 infinity, 3 negative infinity
    int next;

    void Update()
    {
        for (int k = 0; k < 100 && next < values.Length; k++, next++)
        {
            float x = values[next], zero = values[next] * 0f;
            if (special[next] != 0) zero = 0f;
            if (special[next] == 1) x = zero / zero;
            if (special[next] == 2) x = 1f / zero;
            if (special[next] == 3) x = -1f / zero;
            Debug.Log(x.ToString()); Debug.Log(x.ToString("F0")); Debug.Log(x.ToString("F1")); Debug.Log(x.ToString("F2"));
            Debug.Log(x.ToString("F3")); Debug.Log(x.ToString("F6")); Debug.Log(x.ToString("N0")); Debug.Log(x.ToString("N2"));
            Debug.Log(x.ToString("0")); Debug.Log(x.ToString("0.0")); Debug.Log(x.ToString("0.00")); Debug.Log(x.ToString("00"));
            Debug.Log(x.ToString("#,0")); Debug.Log(x.ToString("0.##")); Debug.Log(x.ToString("0.#"));
        }
    }
}
