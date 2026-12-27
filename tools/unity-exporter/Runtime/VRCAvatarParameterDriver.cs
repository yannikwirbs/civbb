// Sets parameters when a state is entered.
using System;
using System.Collections.Generic;
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.Components.VRCAvatarParameterDriver")]
    public sealed class VRCAvatarParameterDriver : StateMachineBehaviour
    {
        public enum ChangeType { Set, Add, Random, Copy }

        [Serializable]
        public sealed class Parameter
        {
            public ChangeType type;
            public string name, source;
            public float value, valueMin, valueMax, chance = 1;
            public bool preventRepeats, convertRange;
            public float sourceMin, sourceMax, destMin, destMax;
        }

        public bool localOnly;
        public List<Parameter> parameters = new List<Parameter>();
    }
}
