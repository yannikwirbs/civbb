// A page of the expression menu.
using System;
using System.Collections.Generic;
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.ScriptableObjects.VRCExpressionsMenu")]
    public sealed class VRCExpressionsMenu : ScriptableObject
    {
        public enum ControlType { Button = 101, Toggle = 102, SubMenu = 103, TwoAxisPuppet = 201, FourAxisPuppet = 202, RadialPuppet = 203 }

        [Serializable]
        public struct Parameter
        {
            public string name;
        }

        [Serializable]
        public sealed class Control
        {
            public string name;
            public ControlType type = ControlType.Button;
            public Parameter parameter;
            public float value = 1;
            public VRCExpressionsMenu subMenu;
            public Parameter[] subParameters = new Parameter[0];
        }

        public List<Control> controls = new List<Control>();
    }
}
