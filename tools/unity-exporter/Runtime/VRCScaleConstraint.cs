// VRChat's scale constraint.
using System;
using System.Collections.Generic;
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Dynamics.Constraint.Components.VRCScaleConstraint")]
    [AddComponentMenu("")]
    public sealed class VRCScaleConstraint : MonoBehaviour
    {
        [Serializable]
        public struct Source
        {
            public Transform SourceTransform;
            public float Weight;
            public Vector3 ParentPositionOffset, ParentRotationOffset;
        }

        [Serializable]
        public struct SourceList
        {
            public Source source0, source1, source2, source3, source4, source5, source6, source7;
            public Source source8, source9, source10, source11, source12, source13, source14, source15;
            public int totalLength;
            public List<Source> overflowList;
        }

        public bool IsActive = true;
        public float GlobalWeight = 1;
        public Transform TargetTransform;
        public bool SolveInLocalSpace, FreezeToWorld, RebakeOffsetsWhenUnfrozen = true;
        public SourceList Sources;
        public Vector3 ScaleAtRest = Vector3.one, ScaleOffset = Vector3.one;
        public bool AffectsScaleX = true, AffectsScaleY = true, AffectsScaleZ = true;
    }
}
