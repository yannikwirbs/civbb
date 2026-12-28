// The names an UdonSharp script needs around UnityEngine.
namespace UdonSharp
{
    public class UdonSharpBehaviour : UnityEngine.Component
    {
        public virtual void Interact() { }
        public virtual void OnPickup() { }
        public virtual void OnDrop() { }
        public virtual void OnPickupUseDown() { }
        public virtual void OnPickupUseUp() { }
        public virtual void OnPlayerJoined(VRC.SDKBase.VRCPlayerApi player) { }
        public virtual void OnPlayerLeft(VRC.SDKBase.VRCPlayerApi player) { }
        // Calls the public method of that name without parameters, at once; nothing when there is none.
        public void SendCustomEvent(string eventName) => UnityEngine.Host.Send(this, eventName);
    }

    // A write to the field through another reference calls the property's setter when it changes the value.
    [System.AttributeUsage(System.AttributeTargets.Field)]
    public sealed class FieldChangeCallbackAttribute : System.Attribute
    {
        public FieldChangeCallbackAttribute(string propertyName) { }
    }
}

namespace VRC.SDK3.Components { static class Nothing { } }
namespace VRC.Udon { static class Nothing { } }
