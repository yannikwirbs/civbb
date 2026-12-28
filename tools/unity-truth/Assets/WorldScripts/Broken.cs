//! A script our compiler refuses: it has no lists.
using System.Collections.Generic;
using UdonSharp;
using UnityEngine;

public class Broken : UdonSharpBehaviour
{
    public Material spare;
    List<int> many = new List<int>();

    void Start()
    {
        many.Add(1);
    }
}
