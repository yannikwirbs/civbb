// The avatar's synced parameters.
using System;
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.ScriptableObjects.VRCExpressionParameters")]
    public sealed class VRCExpressionParameters : ScriptableObject
    {
        public enum ValueType { Int, Float, Bool }

        [Serializable]
        public sealed class Parameter
        {
            public string name;
            public ValueType valueType;
            public bool saved;
            public float defaultValue;
            public bool networkSynced = true;
        }

        public Parameter[] parameters = new Parameter[0];
    }
}
