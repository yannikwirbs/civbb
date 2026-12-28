//! An ordinary behaviour that our compiler would refuse and that no script names.
using System.Linq;
using UnityEngine;

public class Spinning : MonoBehaviour
{
    void Update() => transform.Rotate(0, new[] { 1f, 2f }.Sum() * Time.deltaTime, 0);
}
