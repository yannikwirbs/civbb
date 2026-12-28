//! A second script, which `Door.cs` refers to.
using UdonSharp;
using UnityEngine;

public class Bell : UdonSharpBehaviour
{
    public int rings;

    public void Ring()
    {
        rings++;
        Debug.Log("ring " + rings);
    }
}
