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
        // What travels between the players' clients (ADR 0297).
        public virtual void OnPreSerialization() { }
        public virtual void OnDeserialization() { }
        public virtual void OnOwnershipTransferred(VRC.SDKBase.VRCPlayerApi player) { }
        public void RequestSerialization() => UnityEngine.Host.RequestSerialization(this);
        public void SendCustomNetworkEvent(VRC.Udon.Common.Interfaces.NetworkEventTarget target, string eventName) =>
            UnityEngine.Host.SendNetwork(this, target, eventName);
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
namespace VRC.Udon.Common.Interfaces { public enum NetworkEventTarget { All, Owner, Others, Self } }
namespace VRC.SDK3.UdonNetworkCalling
{
    // A method whose name begins with `_` may be called over the network too.
    [System.AttributeUsage(System.AttributeTargets.Method)]
    public sealed class NetworkCallableAttribute : System.Attribute
    {
        public NetworkCallableAttribute(int maxEventsPerSecond = 5) { }
    }
}
