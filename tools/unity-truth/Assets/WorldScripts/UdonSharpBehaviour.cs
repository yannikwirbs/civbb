//! The base class UdonSharp scripts have, written by us: this project has no VRChat SDK (ADR 0155).
namespace UdonSharp
{
    public abstract class UdonSharpBehaviour : UnityEngine.MonoBehaviour
    {
        public virtual void Interact() { }
    }
}
