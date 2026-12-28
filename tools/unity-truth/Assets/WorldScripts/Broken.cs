//! A script our compiler refuses: it has no lists.
using System.Collections.Generic;
using UdonSharp;

public class Broken : UdonSharpBehaviour
{
    List<int> many = new List<int>();

    void Start()
    {
        many.Add(1);
    }
}
