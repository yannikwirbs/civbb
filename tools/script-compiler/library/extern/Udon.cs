// The names an UdonSharp script needs around UnityEngine.
namespace UdonSharp
{
    public class UdonSharpBehaviour : UnityEngine.Component { }

    // A write to the field through another reference calls the property's setter when it changes the value.
    [System.AttributeUsage(System.AttributeTargets.Field)]
    public sealed class FieldChangeCallbackAttribute : System.Attribute
    {
        public FieldChangeCallbackAttribute(string propertyName) { }
    }
}

namespace VRC.SDKBase { static class Nothing { } }
namespace VRC.SDK3.Components { static class Nothing { } }
namespace VRC.Udon { static class Nothing { } }
