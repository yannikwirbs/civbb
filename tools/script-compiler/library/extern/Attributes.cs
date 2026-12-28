// Attributes scripts carry. Only DefaultExecutionOrder changes the module; the others are the editor's.
using System;

namespace UnityEngine
{
    // Scripts with a lower number hear their messages first (ADR 0301).
    [AttributeUsage(AttributeTargets.Class)]
    public sealed class DefaultExecutionOrder : Attribute { public DefaultExecutionOrder(int order) { } }
    public sealed class SerializeFieldAttribute : Attribute { }
    public sealed class HideInInspectorAttribute : Attribute { }
    [AttributeUsage(AttributeTargets.Field, AllowMultiple = true)]
    public sealed class HeaderAttribute : Attribute { public HeaderAttribute(string header) { } }
    [AttributeUsage(AttributeTargets.Field, AllowMultiple = true)]
    public sealed class SpaceAttribute : Attribute { public SpaceAttribute() { } public SpaceAttribute(float height) { } }
    public sealed class TooltipAttribute : Attribute { public TooltipAttribute(string tooltip) { } }
    public sealed class RangeAttribute : Attribute { public RangeAttribute(float min, float max) { } }
    public sealed class MinAttribute : Attribute { public MinAttribute(float min) { } }
    public sealed class MultilineAttribute : Attribute { public MultilineAttribute() { } public MultilineAttribute(int lines) { } }
    public sealed class TextAreaAttribute : Attribute { public TextAreaAttribute() { } public TextAreaAttribute(int minLines, int maxLines) { } }
    public sealed class ColorUsageAttribute : Attribute
    {
        public ColorUsageAttribute(bool showAlpha) { }
        public ColorUsageAttribute(bool showAlpha, bool hdr) { }
    }
    public sealed class AddComponentMenuAttribute : Attribute
    {
        public AddComponentMenuAttribute(string menuName) { }
        public AddComponentMenuAttribute(string menuName, int order) { }
    }
    public sealed class HelpURLAttribute : Attribute { public HelpURLAttribute(string url) { } }
    public sealed class DisallowMultipleComponentAttribute : Attribute { }
    [AttributeUsage(AttributeTargets.Class, AllowMultiple = true)]
    public sealed class RequireComponentAttribute : Attribute
    {
        public RequireComponentAttribute(Type a) { }
        public RequireComponentAttribute(Type a, Type b) { }
        public RequireComponentAttribute(Type a, Type b, Type c) { }
    }
}

namespace UnityEngine.Serialization
{
    // whoever writes world.json asks Unity for the values, which has read the old names
    [AttributeUsage(AttributeTargets.Field, AllowMultiple = true)]
    public sealed class FormerlySerializedAsAttribute : Attribute { public FormerlySerializedAsAttribute(string oldName) { } }
}

namespace JetBrains.Annotations
{
    public sealed class PublicAPIAttribute : Attribute { public PublicAPIAttribute() { } public PublicAPIAttribute(string comment) { } }
    public sealed class UsedImplicitlyAttribute : Attribute { }
}

namespace UdonSharp
{
    public enum BehaviourSyncMode { Any, None, NoVariableSync, Continuous, Manual }
    // How a script's synced fields travel; without such fields it says nothing.
    public sealed class UdonBehaviourSyncModeAttribute : Attribute { public UdonBehaviourSyncModeAttribute(BehaviourSyncMode mode) { } }
    public enum UdonSyncMode { NotSynced, None, Linear, Smooth }
    // A field every player's client has the owner's value of (ADR 0297).
    public sealed class UdonSyncedAttribute : Attribute
    {
        public UdonSyncedAttribute() { }
        public UdonSyncedAttribute(UdonSyncMode mode) { }
    }
}
