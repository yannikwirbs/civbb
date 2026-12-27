// Names the VRChat class whose serialized data a stand-in holds (ADR 0258).
using System;

namespace Civbb.Exporter.StandIns
{
    [AttributeUsage(AttributeTargets.Class)]
    public sealed class StandsForAttribute : Attribute
    {
        public readonly string Name;

        public StandsForAttribute(string name) => Name = name;
    }
}
